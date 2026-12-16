# Hermes Router 标准更新部署工作流。
# 用法(仓库根):powershell -File scripts/deploy.ps1 [-Init] [-SkipFrontend] [-SkipVerify] [-HealthTimeoutSec 60]
#              [-TestLeg] [-Both]
# 流程:前置检查 → 前端构建 → cargo zigbuild 交叉编译(aarch64-musl 静态) → 推送 →
#       远端 apply-release.sh(互斥锁/备份/原子换入/健康门禁/自动回滚) → 本机端到端验证。
# EINSTEINIUM_V1 D1(EI-03):`-TestLeg` = 只发测试腿(staging,库默认保留);
#       `-Both` = 先测试腿后生产腿(测试腿失败即中止,生产零接触)。缺省 = 只发生产。
# 约定:服务器为 aarch64 Linux(见 deploy/README.md);服务器端零拉取零编译;
#       SSH 免密(docker 组)为前提,-Init 时自动 bootstrap 公钥(需输入一次密码)。
# 注意:本文件必须保存为 UTF-8 with BOM(项目 .ps1 惯例,否则 PS5.1 中文注释致语法错)。
#Requires -Version 5.1
param(
  [switch]$Init,                # 首次部署:初始化远端(公钥/目录/.env/docker 组)
  [switch]$SkipFrontend,        # 跳过前端构建(前端无改动时)
  [switch]$SkipVerify,          # 跳过部署后本机端到端验证
  [switch]$Migrate,             # 库代次落后时:推送后由新二进制在服务器执行一次性 migrate(手动确认开关)
  [switch]$SkipLineageGate,     # 逃生门(显式、留痕;默认关闭 —— 禁静默绕过)
  [switch]$TestLeg,             # 只发测试腿(staging;库默认保留)
  [switch]$Both,                # 先测试腿、后生产腿
  [int]$HealthTimeoutSec = 60   # 远端健康门禁超时(秒)
)
if ($TestLeg -and $Both) { throw '-TestLeg 与 -Both 互斥(只发测试腿 vs 双腿顺序发)' }
$DoTest = ($TestLeg -or $Both)
$DoProd = (-not $TestLeg)
# 原生命令(ssh/scp/npm/cargo)统一用 $LASTEXITCODE 判错;不开 Stop,避免 stderr 警告被误判为终止错误
$ErrorActionPreference = 'Continue'
$Repo = Split-Path -Parent $PSScriptRoot
$Host_ = ''; $Port = 22; $User = ''
$AppPort = 2017; $HealthPath = '/ready'   # CURIUM_V1 D1:本机验证对齐服务端门禁面(/ready 五闸)
$Target = 'aarch64-unknown-linux-musl'; $ZigVer = '0.13.0'
if (Test-Path "$Repo/.env") {
  foreach ($line in Get-Content "$Repo/.env") {
    if ($line -match '^\s*DEPLOY_SSH_(HOST|USER|PORT)=(.+)$') {
      $v = $Matches[2].Trim()
      switch ($Matches[1]) { 'HOST' { $Host_ = $v } 'USER' { $User = $v } 'PORT' { $Port = [int]$v } }
    }
  }
}
if (-not $Host_ -or -not $User) {
  throw 'DEPLOY_SSH_HOST and DEPLOY_SSH_USER must be set in the repository .env'
}
$SshKey = Join-Path (Join-Path $HOME '.ssh') 'id_ed25519'   # 原生参数须用平台分隔符(反斜杠在 Linux 不归一)
$SshBase = @('-o','StrictHostKeyChecking=accept-new','-o','IdentitiesOnly=yes',
  '-o','BatchMode=yes','-i',$SshKey)
$ScpBase = $SshBase + @('-P',"$Port")   # scp 端口为大写 -P(ssh 为小写 -p)
$SshBase = $SshBase + @('-p',"$Port")
$Remote = "$User@$Host_"

function Step([string]$Msg) { Write-Host "`n==> $Msg" -ForegroundColor Cyan }
function Run-Checked([string]$Exe, [string[]]$ExeArgs, [string]$FailMsg, [switch]$Silent) {
  if ($Silent) { & $Exe @ExeArgs 2>&1 | Out-Null }
  else { & $Exe @ExeArgs 2>&1 }
  if ($LASTEXITCODE -ne 0) { throw "$FailMsg (exit=$LASTEXITCODE)" }
}

Step '前置检查'
foreach ($t in @('cargo','ssh','scp','node','npm','rustup','git')) {
  if (-not (Get-Command $t -ErrorAction SilentlyContinue)) { throw "缺少工具: $t" }
}
# 三仓并列:hermes-core 与 hermes-driver 都必须按 pin 检出(否则 path 依赖解析到错误源码)。
$Parent = Split-Path -Parent $Repo
foreach ($pair in @(@('hermes-core','hermes-core-revision'), @('hermes-driver','hermes-driver-revision'))) {
  $sib = Join-Path $Parent $pair[0]
  if (-not (Test-Path (Join-Path $sib '.git'))) { throw "缺少同级检出: $($pair[0])" }
  $want = (Get-Content (Join-Path $Repo (Join-Path '.github' $pair[1])) -Raw).Trim()
  $have = (& git -C $sib rev-parse HEAD).Trim()
  if ($have -ne $want) { throw "$($pair[0]) 未对齐 pin: HEAD=$have, pin=$want" }
}
# zig 按平台取目录(Windows 包名含 .exe,Linux 为裸二进制);PATH 追加用平台分隔符
$IsWinHost = ($env:OS -eq 'Windows_NT')
$zigDir = Join-Path (Join-Path $HOME '.zig') $(if ($IsWinHost) { "zig-windows-x86_64-$ZigVer" } else { "zig-linux-x86_64-$ZigVer" })
$zigExe = Join-Path $zigDir $(if ($IsWinHost) { 'zig.exe' } else { 'zig' })
if (-not (Test-Path $zigExe)) { throw "未找到 zig($zigExe),安装方式见 deploy/README.md" }
$env:PATH = "$zigDir$([IO.Path]::PathSeparator)$env:PATH"
$commit = (& git -C $Repo rev-parse --short HEAD 2>$null)
$dirty  = (& git -C $Repo status --porcelain 2>$null) -ne $null
Write-Host "    仓库: $Repo   HEAD: $commit$(if ($dirty) { '(含未提交改动,一并部署)' })"
Write-Host "    目标: ${Remote}:$Port   应用端口: $AppPort"
Run-Checked 'ssh' ($SshBase + @('-o','ConnectTimeout=8',$Remote,'true')) "SSH 免密不可达 $Remote(先跑 -Init 或手工安装公钥)" -Silent

# ── 前端构建(rust-embed 编译期硬依赖 webui/dist)─────────────────────
if (-not $SkipFrontend) {
  Step '构建前端 (npm ci + npm run build)'
  Push-Location "$Repo/webui"
  try {
    Run-Checked 'npm' @('ci','--no-audit','--no-fund') 'npm ci 失败'
    # UNTRIHEXIUM_V1 令⑫(2026-11-19):编译管线内自动跟随上游图标版
    # (探测新于锁定版 ⇒ 整包同步 + 重产产物;网络不可达回落锁定版,exit 0 不炸)
    Run-Checked 'node' @('../scripts/lobe_auto_sync.mjs') '图标同步失败(非致命,见日志)' -Silent
    Run-Checked 'npm' @('run','build') '前端构建失败'
    # UNQUADUNIUM_V1 令①:公开静态页预渲染(需 Playwright Chromium;缺浏览器不阻断发版,
    # 此时仅退化为服务端文档头 + 客户端渲染)。
    & node @('../scripts/webui_prerender.mjs')
    if ($LASTEXITCODE -ne 0) { Write-Warning '预渲染跳过(Playwright Chromium 不可用):SEO 文档头仍生效' }
  } finally { Pop-Location }
} else { Step '跳过前端构建 (-SkipFrontend)' }
if (-not (Test-Path "$Repo/webui/dist/index.html")) { throw 'webui/dist 缺失,无法编译后端(rust-embed)' }

# ── 交叉编译(静态 musl 二进制)───────────────────────────────────────
Step "交叉编译 cargo zigbuild --target $Target"
Run-Checked 'rustup' @('target','add',$Target) 'rustup target add 失败' -Silent
Push-Location $Repo
# TENNESSINE_V1 D7:构建指纹注入 —— /health.build 可判定线上是否为该提交的构建。
$BuildId = (git rev-parse --short HEAD).Trim()
if ($BuildId) { $env:HERMES_ROUTER_BUILD_ID = $BuildId }
Step "构建指纹 HERMES_ROUTER_BUILD_ID=$($env:HERMES_ROUTER_BUILD_ID)"
try { Run-Checked 'cargo' @('zigbuild','--release','--target',$Target,'-p','hermes-router-server') '交叉编译失败' }
finally { Pop-Location }
$Bin = "$Repo/target/$Target/release/hermes-router"   # 正斜杠双平台通用(此路径会作为 scp 原生参数)
if (-not (Test-Path $Bin)) { throw "二进制不存在: $Bin" }
$BinSize = [math]::Round((Get-Item $Bin).Length / 1MB, 1)

# ── PLUMBUM_V1 D13(第七十一次业主令⑮ / 审计 PB-80):**发版代次同源硬前置** ────
# 事故实证:回退把二进制与库一起退回 5 个批次前(migration 75–89 不在线上库、
# `/admin/*` 多处 404),而仓库早已为该类事故造过闸(`release_lineage.mjs`)——
# 它当时只出现在文档一行里,没有接进发版流程 ⇒ 同类事故复发。本步把它接成**推送前**
# 的硬前置,判据只用两个数:待发二进制声明的迁移链尾 ⇄ 线上库 max(version):
#   ① 库比码新 ⇒ 旧码会 SELECT 已改列 = crash loop/静默错误 ⇒ **拒绝发版**;
#   ② 库比码旧 ⇒ 本次将执行迁移 ⇒ 必须显式 -AllowMigrations(且待应用迁移里含
#      不可逆 DDL 时,另需按 release_lineage 要求确认);
#   ③ 取不到线上代次(远端无 python3 等)⇒ **拒绝**(禁「取不到就当通过」)。
if (-not $SkipLineageGate) {
  Step '发版代次同源闸 (PLUMBUM_V1 D13)'
  $dbInit = Get-Content "$Repo/rust/interface/api/src/db_init.rs" -Raw
  $m = [regex]::Match($dbInit, 'SCHEMA_GENERATION:\s*i64\s*=\s*(\d+)')
  if (-not $m.Success) { throw '代次闸:读不到 SCHEMA_GENERATION(常量改名或载体搬家?)' }
  $localLatest = [int]$m.Groups[1].Value
  # 每条腿各自过闸(库路径不同;只查本次真正要发布的腿)。
  # ⚠ 只比**网关链**(1..999):账本是三链共表(网关 1..999 / 身份 1000..1999 /
  # 商务 2000+),取全表 max = 商务链尾(实测线上 3001)⇒ 与 MIGRATIONS_LATEST
  # 恒不等,闸会假红。判据对象 = 网关链自身代次。
  # 远端主目录实测(禁假设 /home/$User:OpenWrt/嵌入式 root 主目录 = /root)
  $RemoteHome = (& ssh @SshBase $Remote 'echo $HOME' 2>$null | Select-Object -Last 1)
  if (-not $RemoteHome) { throw '代次闸:取不到远端 HOME(ssh 失败?)' }
  $MigratePending = @()
  $legs = @()
  if ($DoTest) { $legs += @{ Name = '测试腿'; Db = "$RemoteHome/hermes-router-test/db/hermes-router.db" } }
  if ($DoProd) { $legs += @{ Name = '生产腿'; Db = "$RemoteHome/hermes-router/db/hermes-router.db" } }
  foreach ($leg in $legs) {
    $remoteDb = $leg.Db
    # PowerShell 变量名合法字符含 `?`:裸 $remoteDb?mode 会整体当未定义变量展开为空,
    # sqlite 侧落到名为 =ro 的空库报 no such table。用 ${} 定界变量 + 独立 URI 变量。
    $dbUri = "file:${remoteDb}?mode=ro"
    $py = "import sqlite3;c=sqlite3.connect('$dbUri',uri=True);print(c.execute('pragma user_version').fetchone()[0])"
    $remoteLatestRaw = (& ssh @SshBase $Remote "python3 -c `"$py`"" 2>&1 | Select-Object -Last 1)
    $remoteLatest = 0
    if (-not [int]::TryParse("$remoteLatestRaw".Trim(), [ref]$remoteLatest)) {
      throw "$($leg.Name)代次闸:取不到线上库代次(远端 python3/sqlite 只读查询失败): $remoteLatestRaw"
    }
    Write-Host "    [$($leg.Name)] 码链尾 = $localLatest   线上库代次 = $remoteLatest"
    if ($remoteLatest -gt $localLatest) {
      throw "$($leg.Name)代次闸:线上库($remoteLatest)比待发二进制($localLatest)新 —— 拒绝发版(旧码读新库 = 已知 crash loop 组合)"
    }
    if ($remoteLatest -lt $localLatest -and -not $Migrate) {
      throw "$($leg.Name)代次闸:库代次落后($remoteLatest → $localLatest);先在服务器执行一次性迁移(./hermes-router migrate --db db/hermes-router.db)或加 -Migrate 由脚本代跑"
    }
    if ($remoteLatest -lt $localLatest) { $script:MigratePending += $leg.Name }
    Write-Host "    [$($leg.Name)] 代次判据就绪:$(if ($remoteLatest -eq $localLatest) { '同源(库=码)' } else { "待一次性迁移($remoteLatest → $localLatest,已显式确认)" })"
  }
} else {
  Write-Host '    [WARN] 代次同源闸被 -SkipLineageGate 显式跳过(留痕:该次发版无代次判据)' -ForegroundColor Yellow
}

Write-Host "    产物: $Bin ($BinSize MB)"

# ── 可选:首次初始化(公钥安装 + 远端目录/.env + docker 组)────────────
if ($Init) {
  Step '首次初始化(交互式:需输入一次 SSH 密码)'
  if (-not (Test-Path "$SshKey.pub")) {
    Run-Checked 'ssh-keygen' @('-t','ed25519','-f',$SshKey,'-N','""') 'ssh-keygen 失败'
  }
  $pub = (Get-Content "$SshKey.pub" -Raw).Trim()
  $initScript = Get-Content "$Repo/deploy/remote/init-remote.sh" -Raw
  Write-Host "    输入 $Remote 的 SSH 密码:"
  & ssh -o StrictHostKeyChecking=accept-new -p $Port $Remote "mkdir -p ~/.ssh && chmod 700 ~/.ssh && grep -qxF '$pub' ~/.ssh/authorized_keys 2>/dev/null || echo '$pub' >> ~/.ssh/authorized_keys; chmod 600 ~/.ssh/authorized_keys"
  if ($LASTEXITCODE -ne 0) { throw '公钥安装失败' }
  # YTTERBIUM_V1 D2:管理员 = 首个注册用户;CF-04(CALIFORNIUM D1)起不再收集
  # ADMIN_EMAIL/ADMIN_PASSWORD(后端零读者,.env 不再写入)。
  $initScript | & ssh @SshBase $Remote "bash -s -- `"$User`""
  if ($LASTEXITCODE -ne 0) { throw '远端初始化失败(目录/.env/docker 组)' }
}

# ── 推送资产(按腿;测试腿资产同源,禁人工拷贝)─────────────────────
function Deploy-Leg(
  [string]$LegDir,
  [string]$Script,
  [string]$Marker,
  [hashtable[]]$Files,
  [string]$Container,
  [switch]$RunMigrate
) {
  Step "推送资产到 ${Remote}:~/$LegDir"
  if ($LegDir -eq 'hermes-router-test') {
    # 首次建腿:目录 + 从生产腿复制 .env(600;已存在则保留)
    Run-Checked 'ssh' ($SshBase + @($Remote,
      "mkdir -p ~/hermes-router-test/db ~/hermes-router-test/backups && ([ -f ~/hermes-router-test/.env ] || (cp ~/hermes-router/.env ~/hermes-router-test/.env && chmod 600 ~/hermes-router-test/.env))"
    )) '远端测试腿初始化失败' -Silent
    # TENNESSINE_V1 D7:测试腿必须以**明文 HTTP 的 LAN 真址**作为 public base。
    # 缺省时 resolve_oauth_base 会推 https ⇒ 授权回跳/身份 OAuth cookie 全部不可达
    # (本机 e2e 靠 e2e_boot.mjs 注入同一变量才通)。幂等:已有则改写,无则追加。
    $TestBase = "http://${Host_}:2018"
    Run-Checked 'ssh' ($SshBase + @($Remote,
      "touch ~/hermes-router-test/.env && sed -i '/^HERMES_ROUTER_PUBLIC_BASE_URL=/d' ~/hermes-router-test/.env && echo 'HERMES_ROUTER_PUBLIC_BASE_URL=$TestBase' >> ~/hermes-router-test/.env"
    )) '写入测试腿 HERMES_ROUTER_PUBLIC_BASE_URL 失败' -Silent
  } else {
    Run-Checked 'ssh' ($SshBase + @($Remote,'mkdir -p ~/hermes-router/db ~/hermes-router/backups')) '远端建目录失败' -Silent
  }
  foreach ($f in $Files) {
    Run-Checked 'scp' ($ScpBase + @($f.src, "${Remote}:$LegDir/$($f.dst)")) "scp 失败: $($f.src)"
  }
  Write-Host "    已上传 $($Files.Count) 个文件(二进制 $BinSize MB)"

  if ($RunMigrate) {
    Step "一次性迁移 $LegDir(新二进制离线执行;先停容器 = 唯一写者窗口)"
    Run-Checked 'ssh' ($SshBase + @($Remote,
      "cd ~/$LegDir && (docker stop $Container >/dev/null 2>&1 || true) && chmod +x hermes-router.new && ./hermes-router.new migrate --db db/hermes-router.db"
    )) '一次性迁移失败(结构漂移按 deploy/README 手工处置;见上方输出)'
  }

  Step "远端上线 $LegDir(健康门禁 $HealthTimeoutSec 秒)"
  $out = & ssh @SshBase $Remote "bash ~/$LegDir/$Script $HealthTimeoutSec" 2>&1
  $out | ForEach-Object { Write-Host "    $_" }
  $text = ($out -join "`n")
  if ($LASTEXITCODE -ne 0 -or $text -notmatch $Marker) {
    throw "远端上线失败($LegDir;详见上方输出)"
  }
}

$testFiles = @(
  @{ src = "$Repo/deploy/remote/apply-test.sh";       dst = 'apply-test.sh' },
  @{ src = "$Repo/deploy/remote/docker-compose-test.yml"; dst = 'docker-compose-test.yml' },
  @{ src = "$Repo/deploy/Dockerfile";                 dst = 'Dockerfile' },
  @{ src = $Bin;                                      dst = 'hermes-router.new' }
)
$prodFiles = @(
  @{ src = "$Repo/deploy/remote/apply-release.sh";    dst = 'apply-release.sh' },
  @{ src = "$Repo/deploy/docker-compose.yml";         dst = 'docker-compose.yml' },
  @{ src = "$Repo/deploy/Dockerfile";                 dst = 'Dockerfile' },
  @{ src = $Bin;                                      dst = 'hermes-router.new' }
)

# 先测试、后生产:测试腿失败即中止,生产零接触。
if ($DoTest) {
  Deploy-Leg -LegDir 'hermes-router-test' -Script 'apply-test.sh' -Marker 'TEST_PASS' -Files $testFiles -Container 'hermes-router-test' -RunMigrate:($MigratePending -contains '测试腿')
}
if ($DoProd) {
  # 生产前对测试腿做一次**真实业务验证**(不只 /ready):能证明新库+新码在真实链路上可用,
  # 否则生产一旦闸门只查静态就绪,新代次缺陷会直接落到业主面前。
  if ($DoTest) {
    Step '生产前测试腿业务验证(真实调用链)'
    $tv = Invoke-RestMethod -Uri "http://${Host_}:2018/ready" -TimeoutSec 10
    if ($tv.ready -ne $true -or $tv.db -ne 'ok') { throw "测试腿业务验证失败: /ready 未就绪(生产零接触)" }
    if ($tv.provider_instances_active_total -lt 1) { throw "测试腿业务验证失败: 无可用提供商实例(生产零接触)" }
    Write-Host "    测试腿业务验证通过: instances=$($tv.provider_instances_active_total) db=$($tv.db)"
  } else {
    Write-Host '    [WARN] 本次未经测试腿(未用 -Both/-TestLeg),生产直接发版' -ForegroundColor Yellow
  }
  Deploy-Leg -LegDir 'hermes-router' -Script 'apply-release.sh' -Marker 'APPLY_OK' -Files $prodFiles -Container 'hermes-router' -RunMigrate:($MigratePending -contains '生产腿')
}

# ── 本机端到端验证(每条已发布腿各验一次)────────────────────────────
if (-not $SkipVerify) {
  $checks = @()
  if ($DoTest) { $checks += @{ Name = '测试腿'; Port = 2018; Role = 'staging' } }
  if ($DoProd) { $checks += @{ Name = '生产腿'; Port = $AppPort; Role = $null } }
  foreach ($c in $checks) {
    Step "本机验证 $($c.Name) http://${Host_}:$($c.Port)"
    $h = $null
    foreach ($i in 1..10) {
      try { $h = Invoke-RestMethod -Uri "http://${Host_}:$($c.Port)$HealthPath" -TimeoutSec 5; break }
      catch { Start-Sleep 3 }
    }
    if (-not $h -or $h.ready -ne $true) { throw "$($c.Name)无法通过 $HealthPath 就绪门禁(检查防火墙/端口映射)" }
    if ($c.Role -and $h.deployment_role -ne $c.Role) {
      throw "$($c.Name)部署角色 = $($h.deployment_role),期望 $($c.Role)(compose 资产未同源?)"
    }
    Write-Host "    $HealthPath => ready=$($h.ready) db=$($h.db) role=$($h.deployment_role) instances=$($h.provider_instances_active_total) secret=$($h.master_secret_source)"
  }
}

$legs = @()
if ($DoTest) { $legs += 'test:2018' }
if ($DoProd) { $legs += "prod:$AppPort" }
$legsText = $legs -join ' + '
Write-Host "`n✓ 部署完成 [$legsText]  (HEAD $commit$(if ($dirty) { ' + 未提交改动' }))" -ForegroundColor Green
if ($DoTest) { Write-Host "  测试腿库:默认保留(发版不覆盖);需复刻生产时手工 bash ~/hermes-router-test/apply-test.sh --refresh-db" }
if ($DoProd) { Write-Host "  回滚: ssh $Remote `"cd ~/hermes-router && cp backups/`$(ls -1t backups | head -1) hermes-router.new && bash apply-release.sh 60`"" }

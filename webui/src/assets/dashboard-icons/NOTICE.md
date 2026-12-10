# 品牌图标素材 · dashboard-icons 通道（WO-123 令⑪）

业主钦定：**非 AI 生态的品牌图标**（github、gitlab、linux.do、qq、telegram、
google 等）一律取自 [homarr-labs/dashboard-icons](https://github.com/homarr-labs/dashboard-icons)
的 SVG，禁止用 AI 生态图标库（`../lobe/`）顶替；lobe 池仅限 AI 生态相关位
（驱动 / 模型厂商 / 生态图鉴）。

## 台账纪律

- **每一枚 SVG** 必须逐字对上 `lock.json` 的 sha256（门禁 = sprite `--check`
  + `vendor_icon_parity`）。
- 出处 = dashboard-icons 仓 `svg/` 原样取回，禁二次加工（改色/改形）；
  升级 = 取新版本逐枚重算哈希并更新 `version`（= 上游 HEAD commit）。
- 键空间与 lobe 池冲突即红（`scripts/webui_sprite.mjs` 建表期拒绝）：
  品牌从 lobe 迁出（如 github/google）时必须同步删 lobe 侧文件与 lock 条目。

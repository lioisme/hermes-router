#!/usr/bin/env python3
"""opencode_free_probe.py — OpenCode 免费模型 py 实测探针(py3.9 兼容)(THORIUM_V1 D10.2/令⑫)。

令文顺序硬约束:「使用 py 等脚本成功请求到了免费模型后,再适配和测试驱动」。
本件 = 指纹全轴复刻(opencode/latest/2.2.5/cli;OPENCODE_FINGERPRINT_V2 §1-§9;
SEABORGIUM_V1 D11/O-50 重基) +
真实请求 `https://opencode.ai/inference/openai/v1/chat/completions`(匿名 `Bearer public`)。
注:py TLS 指纹 ≠ Bun ⇒ 本件匿名臂按判定基线预期 403/429(形状复跑器,非 TLS 放行器);
TLS 层放行复现住驱动 bunproxy(O-50)。

判读(输出 JSON 到 stdout,退出码):
  200  = 免费模型实测成功(SSE/JSON 均收)—— 驱动适配( D10.3)解锁;
  403  = 上游免费档关闭(FreeTierError)—— 按实测态登记基线 + SKIP 纪律,禁凑假冒绿;
  429  = 额度耗尽(FreeUsageLimitError)—— 同上,基线态为「形状可达,额度窗口外」;
  其它 = 上游形态漂移 ⇒ 触发复测协议(基线改判)。

用法:python3 opencode_free_probe.py [--base https://opencode.ai/inference/openai/v1]
                                  [--model <name>] [--key <apikey>] [--json]
环境变量:OPENCODE_API_KEY(有则带 Key 档;无则匿名 Bearer public)
"""

import argparse
import hashlib
import json
import secrets
import sys
import time
import urllib.error
import urllib.request

ZEN = "https://opencode.ai/inference/openai/v1"
UA = "opencode/latest/2.2.5/cli"

CHARS = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"


def sortable_id(prefix: str, descending: bool, timestamp_ms=None) -> str:
    """opencode 标识复刻(v2.x packages/schema/src/identifier.ts):
    26 位 = 12 hex 时间段(ts*0x1000 + counter,48 位,descending 取反) + 14 base62 随机。
    同毫秒连发时低位呈**递增计数器**(2.1.4 实变;旧 2.1.3 = 随机)。
    """
    ts = timestamp_ms if timestamp_ms is not None else time.time_ns() // 1_000_000
    counter = 1  # 单发进程内首枚
    current = (ts * 0x1000 + counter) & 0xFFFFFFFFFFFF
    value = (~current) & 0xFFFFFFFFFFFF if descending else current
    time_hex = "".join(f"{(value >> s) & 0xFF:02x}" for s in (40, 32, 24, 16, 8, 0))
    rnd = "".join(CHARS[b % 62] for b in secrets.token_bytes(14))
    return prefix + time_hex + rnd


def build_request(base: str, model: str, api_key: str) -> tuple[str, bytes, dict]:
    session = sortable_id("ses_", descending=True)
    affinity = session  # 无父会话 ⇒ affinity = session 自身(Mirror)
    headers = {
        # 恒发标识头(2.2.5 真机抓包重录;x-session-id 随 2.2.5 改小写;
        # project 40 hex 形态 = sha256(session) 截取,与 bunproxy 派生同源)
        "x-opencode-session-id": session,
        "x-session-affinity": affinity,
        "x-opencode-session": affinity,
        "x-session-id": affinity,
        "x-opencode-project": hashlib.sha256(session.encode()).hexdigest()[:40],
        "x-opencode-client": "cli",
        "User-Agent": UA,
        # 追踪对(2.2.5 恒发;确定性派生,形状 = 官方实录)
        "b3": "-".join(
            [hashlib.sha256(session.encode()).hexdigest()[:32],
             hashlib.sha256((session + "span").encode()).hexdigest()[:16],
             "1",
             hashlib.sha256((session + "parent").encode()).hexdigest()[:16]]
        ),
        "traceparent": (
            f"00-{hashlib.sha256(session.encode()).hexdigest()[:32]}"
            f"-{hashlib.sha256((session + 'span').encode()).hexdigest()[:16]}-01"
        ),
        # 认证(匿名免费档 = Bearer public;Key 档 = 实 Key)
        "Authorization": f"Bearer {api_key}",
        "Content-Type": "application/json",
        "Accept": "text/event-stream",
    }
    body = {
        # body 键序 = 仓内 BODY_ORDER 声明(serde preserve_order 同源)
        "model": model,
        "messages": [{"role": "user", "content": "Say OK."}],
        "tools": [
            {"type": "function", "function": {"name": n, "description": f"client tool {n}",
             "parameters": {"type": "object", "properties": {}}}}
            for n in ("edit", "glob", "grep", "question", "read", "shell",
                      "skill", "subagent", "webfetch", "websearch", "write",
                      "execute")
        ],
        "stream": True,
    }
    return session, json.dumps(body, separators=(",", ":")).encode(), headers


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", default=ZEN)
    ap.add_argument("--model", default="claude-haiku-4-5")
    ap.add_argument("--key", default="")
    ap.add_argument("--json", action="store_true", help="stdout 输出 JSON 读数")
    args = ap.parse_args()
    api_key = args.key or "public"

    session, payload, headers = build_request(args.base, args.model, api_key)
    url = f"{args.base.rstrip('/')}/chat/completions"
    req = urllib.request.Request(url, data=payload, headers=headers, method="POST")
    started = time.time()
    try:
        with urllib.request.urlopen(req, timeout=120) as resp:
            status = resp.status
            ctype = resp.headers.get("content-type", "")
            if "text/event-stream" in ctype:
                frames, saw_done, sample = 0, False, ""
                for raw in resp:
                    line = raw.decode("utf-8", "replace").strip()
                    if not line.startswith("data: "):
                        continue
                    payload_str = line[6:]
                    if payload_str == "[DONE]":
                        saw_done = True
                        break
                    frames += 1
                    if not sample:
                        sample = payload_str[:160]
                verdict, detail = "success", {
                    "sse_frames": frames, "sse_done": saw_done, "first_frame": sample,
                }
            else:
                body = resp.read().decode("utf-8", "replace")
                verdict, detail = "success", {"json_head": body[:200]}
    except urllib.error.HTTPError as e:
        status = e.code
        body = e.read().decode("utf-8", "replace")
        verdict = {403: "free_tier_closed", 429: "free_quota_exhausted"}.get(status, "shape_drift")
        detail = {"error_head": body[:220]}
    except Exception as e:  # noqa: BLE001
        status, verdict, detail = 0, "transport_error", {"error": str(e)[:200]}

    readout = {
        "base": args.base,
        "model": args.model,
        "auth": "key" if args.key else "anonymous",
        "ua": UA,
        "session": session,
        "status": status,
        "verdict": verdict,
        "latency_ms": int((time.time() - started) * 1000),
        "detail": detail,
    }
    if args.json:
        print(json.dumps(readout, ensure_ascii=False, indent=2))
    else:
        print(f"[{verdict}] HTTP {status} in {readout['latency_ms']}ms — {detail}")
    # 退出码:200 = 0(适配解锁);403/429 = 2(基线态登记,SKIP 纪律);其余 = 1
    return {200: 0, 403: 2, 429: 2}.get(status, 1)


if __name__ == "__main__":
    sys.exit(main())

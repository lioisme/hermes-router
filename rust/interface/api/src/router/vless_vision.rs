//! OGANESSON_V1 T4.4(要求 1):`xtls-rprx-vision` 流内协议(客户端侧)。
//!
//! 与 Xray `proxy/proxy.go` 的 `VisionWriter`/`VisionReader`/`XtlsPadding`/
//! `XtlsUnpadding`/`XtlsFilterTls` 对齐:
//! * 上行:VLESS 请求头之后,每个写出块封装为 `[uuid16 仅首帧][cmd 1B]
//!   [contentLen 2B BE][paddingLen 2B BE][content][zero padding]`;填充在识别到
//!   内层 TLS 前按短/长规则随机,内层 TLS 1.3 出现完整应用数据记录后转入
//!   Direct(splice):双方绕过外层 TLS,直接在内层 TCP 上收发;
//! * 下行:按同一帧格式解包并剔除填充,识别到 Direct 后同样切到裸 TCP;
//! * 外层传输仅允许 TLS1.3 / REALITY 直连(RAW/TCP);`BoundedIo` 把 rustls 的
//!   读取限制在单条外层 TLS 记录内,切换 splice 时不会丢失或吞掉后续裸字节。

use std::io::Read as _;
use std::pin::Pin;
use std::task::{Context, Poll};

use rand::Rng;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

use super::vless_bridge::BoxStream;

fn io_err(e: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

// ─── 记录边界包装:rustls 只看得到当前一条 TLS 记录 ──────────────────────────

pub(crate) struct BoundedIo {
    rd: Option<OwnedReadHalf>,
    wr: Option<OwnedWriteHalf>,
    hdr: [u8; 5],
    hdr_fill: usize,
    hdr_pos: usize,
    body_remaining: usize,
    need_header: bool,
}

impl BoundedIo {
    pub(crate) fn new(rd: OwnedReadHalf, wr: OwnedWriteHalf) -> Self {
        Self {
            rd: Some(rd),
            wr: Some(wr),
            hdr: [0u8; 5],
            hdr_fill: 0,
            hdr_pos: 0,
            body_remaining: 0,
            need_header: true,
        }
    }
}

impl AsyncRead for BoundedIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let started = buf.filled().len();
        loop {
            if buf.remaining() == 0 {
                return Poll::Ready(Ok(()));
            }
            if this.need_header {
                while this.hdr_fill < 5 {
                    let mut rb = ReadBuf::new(&mut this.hdr[this.hdr_fill..]);
                    let rd = match this.rd.as_mut() {
                        Some(rd) => rd,
                        None => return Poll::Ready(Err(io_err("bounded io read half taken"))),
                    };
                    match Pin::new(rd).poll_read(cx, &mut rb) {
                        Poll::Pending => {
                            // 先交付已写入 buf 的字节,下次接着取头
                            return if buf.filled().len() > started {
                                Poll::Ready(Ok(()))
                            } else {
                                Poll::Pending
                            };
                        }
                        Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                        Poll::Ready(Ok(())) => {
                            let n = rb.filled().len();
                            if n == 0 {
                                return Poll::Ready(Ok(()));
                            }
                            this.hdr_fill += n;
                        }
                    }
                }
                let len = u16::from_be_bytes([this.hdr[3], this.hdr[4]]) as usize;
                this.hdr_fill = 0;
                this.hdr_pos = 0;
                this.body_remaining = len;
                this.need_header = false;
            }
            // 先交付记录头,再交付记录体(调用方看到的是含头的完整 TLS 记录)
            if this.hdr_pos < 5 {
                let n = (5 - this.hdr_pos).min(buf.remaining());
                buf.put_slice(&this.hdr[this.hdr_pos..this.hdr_pos + n]);
                this.hdr_pos += n;
                if this.hdr_pos == 5 && this.body_remaining == 0 {
                    this.need_header = true;
                }
                if buf.remaining() == 0 {
                    return Poll::Ready(Ok(()));
                }
                continue;
            }
            if this.body_remaining > 0 {
                let cap = this.body_remaining.min(buf.remaining()).min(8192);
                let mut tmp = [0u8; 8192];
                let mut rb = ReadBuf::new(&mut tmp[..cap]);
                let rd = match this.rd.as_mut() {
                    Some(rd) => rd,
                    None => return Poll::Ready(Err(io_err("bounded io read half taken"))),
                };
                match Pin::new(rd).poll_read(cx, &mut rb) {
                    Poll::Pending => {
                        return if buf.filled().len() > started {
                            Poll::Ready(Ok(()))
                        } else {
                            Poll::Pending
                        };
                    }
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(())) => {
                        let n = rb.filled().len();
                        if n == 0 {
                            return Poll::Ready(Ok(()));
                        }
                        buf.put_slice(&tmp[..n]);
                        this.body_remaining -= n;
                        if this.body_remaining == 0 {
                            this.need_header = true;
                        }
                        return Poll::Ready(Ok(()));
                    }
                }
            }
            // body 交付完:hdr_pos==5 && body_remaining==0
            this.need_header = true;
            continue;
        }
    }
}

impl AsyncWrite for BoundedIo {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        match this.wr.as_mut() {
            Some(wr) => Pin::new(wr).poll_write(cx, data),
            None => Poll::Ready(Err(io_err("bounded io write half taken"))),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        match this.wr.as_mut() {
            Some(wr) => Pin::new(wr).poll_flush(cx),
            None => Poll::Ready(Err(io_err("bounded io write half taken"))),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        match this.wr.as_mut() {
            Some(wr) => Pin::new(wr).poll_shutdown(cx),
            None => Poll::Ready(Ok(())),
        }
    }
}

// ─── 可切换的外层 TLS/裸 TCP 载体 ───────────────────────────────────────────

pub(crate) struct VisionIo {
    tls: Option<Box<tokio_rustls::client::TlsStream<BoundedIo>>>,
    raw_rd: Option<OwnedReadHalf>,
    raw_wr: Option<OwnedWriteHalf>,
    prefix: Vec<u8>,
    prefix_pos: usize,
}

impl VisionIo {
    pub(crate) fn new(tls: tokio_rustls::client::TlsStream<BoundedIo>) -> Self {
        Self {
            tls: Some(Box::new(tls)),
            raw_rd: None,
            raw_wr: None,
            prefix: Vec::new(),
            prefix_pos: 0,
        }
    }

    /// 上行切裸 TCP:Direct 帧必须已经过外层 TLS 冲刷完毕。
    pub(crate) fn switch_write_raw(&mut self) -> std::io::Result<()> {
        if self.raw_wr.is_none() {
            let tls = match self.tls.as_mut() {
                Some(tls) => tls,
                None => return Err(io_err("vision: outer tls missing")),
            };
            let (io, _conn) = tls.get_mut();
            self.raw_wr = io.wr.take();
        }
        if self.raw_wr.is_none() {
            return Err(io_err("vision: raw write half unavailable"));
        }
        if self.raw_rd.is_some() {
            self.tls = None;
        }
        Ok(())
    }

    /// 下行切裸 TCP:先把 rustls 内部尚未取走的明文收进前缀,再拿走裸读半。
    pub(crate) fn switch_read_raw(&mut self) -> std::io::Result<()> {
        if self.raw_rd.is_none() {
            let tls = match self.tls.as_mut() {
                Some(tls) => tls,
                None => return Err(io_err("vision: outer tls missing")),
            };
            let (io, conn) = tls.get_mut();
            let mut tmp = [0u8; 4096];
            loop {
                match conn.reader().read(&mut tmp) {
                    Ok(0) => break,
                    Ok(n) => self.prefix.extend_from_slice(&tmp[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }
            self.raw_rd = io.rd.take();
        }
        if self.raw_rd.is_none() {
            return Err(io_err("vision: raw read half unavailable"));
        }
        if self.raw_wr.is_some() {
            self.tls = None;
        }
        Ok(())
    }
}

impl AsyncRead for VisionIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if this.prefix_pos < this.prefix.len() {
            let n = (this.prefix.len() - this.prefix_pos).min(buf.remaining());
            buf.put_slice(&this.prefix[this.prefix_pos..this.prefix_pos + n]);
            this.prefix_pos += n;
            if this.prefix_pos >= this.prefix.len() {
                this.prefix.clear();
                this.prefix_pos = 0;
            }
            return Poll::Ready(Ok(()));
        }
        if let Some(rd) = this.raw_rd.as_mut() {
            return Pin::new(rd).poll_read(cx, buf);
        }
        let tls = match this.tls.as_mut() {
            Some(tls) => tls,
            None => return Poll::Ready(Ok(())),
        };
        // 先把 rustls 已解密的明文同步搬出:此路径不会触发新的裸 TCP 读。
        {
            let (_io, conn) = tls.get_mut();
            let dst = buf.initialize_unfilled();
            match conn.reader().read(dst) {
                Ok(n) if n > 0 => {
                    buf.advance(n);
                    return Poll::Ready(Ok(()));
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Poll::Ready(Err(e)),
            }
        }
        // 每次异步读只让 rustls 拉取一条外层 TLS 记录:1 字节缓冲会令
        // tokio-rustls 的读循环立即停下,避免把 splice 后的裸字节当记录预读。
        let mut one = [0u8; 1];
        let mut rb = ReadBuf::new(&mut one);
        match Pin::new(tls.as_mut()).poll_read(cx, &mut rb) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {
                let n = rb.filled().len();
                buf.put_slice(&one[..n]);
                if n > 0 {
                    // 同一外层记录里已解密的其余明文同步取出(不触发新的裸读)
                    let (_io, conn) = tls.get_mut();
                    let dst = buf.initialize_unfilled();
                    match conn.reader().read(dst) {
                        Ok(m) if m > 0 => buf.advance(m),
                        _ => {}
                    }
                }
                Poll::Ready(Ok(()))
            }
        }
    }
}

impl AsyncWrite for VisionIo {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        if let Some(wr) = this.raw_wr.as_mut() {
            return Pin::new(wr).poll_write(cx, data);
        }
        match this.tls.as_mut() {
            Some(tls) => Pin::new(tls.as_mut()).poll_write(cx, data),
            None => Poll::Ready(Err(io_err("vision: no write path"))),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if let Some(wr) = this.raw_wr.as_mut() {
            return Pin::new(wr).poll_flush(cx);
        }
        match this.tls.as_mut() {
            Some(tls) => Pin::new(tls.as_mut()).poll_flush(cx),
            None => Poll::Ready(Ok(())),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if let Some(wr) = this.raw_wr.as_mut() {
            return Pin::new(wr).poll_shutdown(cx);
        }
        match this.tls.as_mut() {
            Some(tls) => Pin::new(tls.as_mut()).poll_shutdown(cx),
            None => Poll::Ready(Ok(())),
        }
    }
}

/// 对外层的统一引用:普通隧道是 `BoxStream`,Vision 隧道是 `VisionIo`(需要切裸 TCP)。
pub(crate) enum TunnelInner {
    Plain(BoxStream),
    Vision(VisionIo),
}

impl TunnelInner {
    pub(crate) fn poll_read(
        &mut self,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self {
            Self::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Self::Vision(v) => Pin::new(v).poll_read(cx, buf),
        }
    }

    pub(crate) fn poll_write(
        &mut self,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self {
            Self::Plain(s) => Pin::new(s).poll_write(cx, data),
            Self::Vision(v) => Pin::new(v).poll_write(cx, data),
        }
    }

    pub(crate) fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self {
            Self::Plain(s) => Pin::new(s).poll_flush(cx),
            Self::Vision(v) => Pin::new(v).poll_flush(cx),
        }
    }

    pub(crate) fn poll_shutdown(&mut self, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self {
            Self::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Self::Vision(v) => Pin::new(v).poll_shutdown(cx),
        }
    }
}

// ─── Vision 状态机(对应 Xray TrafficState + VisionWriter/VisionReader)──────

const VISION_LONG_THRESHOLD: usize = 900;
const VISION_SHORT_RANGE: u16 = 256;
const VISION_LONG_RANGE: u16 = 500;
const VISION_LONG_BASE: usize = 900;
const VISION_MAX_BUFFER: usize = 8192;
const VISION_FRAME_OVERHEAD: usize = 21; // uuid16 + header5
const VISION_WRITE_CHUNK: usize = VISION_MAX_BUFFER - VISION_FRAME_OVERHEAD;

pub(crate) struct Vision {
    uuid: [u8; 16],
    // 双向共享的过滤状态(Xray TrafficState 的共享字段)
    packet_to_filter: i32,
    is_tls: bool,
    is_tls12_or_above: bool,
    enable_xtls: bool,
    remaining_server_hello: i32,
    cipher: u16,
    // 上行写方向(Outbound writer)
    write_uuid_pending: bool,
    out_is_padding: bool,
    pub(crate) write_direct: bool,
    pub(crate) switch_write_after_flush: bool,
    // 下行读方向(Outbound reader)
    out_within_padding: bool,
    out_rem_cmd: i32,
    out_rem_content: i32,
    out_rem_padding: i32,
    out_current_cmd: u8,
    pub(crate) read_direct: bool,
}

impl Vision {
    pub(crate) fn new(uuid: [u8; 16]) -> Self {
        Self {
            uuid,
            packet_to_filter: 8,
            is_tls: false,
            is_tls12_or_above: false,
            enable_xtls: false,
            remaining_server_hello: -1,
            cipher: 0,
            write_uuid_pending: true,
            out_is_padding: true,
            write_direct: false,
            switch_write_after_flush: false,
            out_within_padding: true,
            out_rem_cmd: -1,
            out_rem_content: -1,
            out_rem_padding: -1,
            out_current_cmd: 0,
            read_direct: false,
        }
    }

    pub(crate) fn initial_pending(&self) -> bool {
        self.out_rem_cmd == -1 && self.out_rem_content == -1 && self.out_rem_padding == -1
    }

    /// XtlsFilterTls:识别内层 TLS(ClientHello/ServerHello),判断是否进入
    /// XTLS splice(仅 TLS1.3 且非 CCM_8 套件)。
    fn filter_tls(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        self.packet_to_filter -= 1;
        if data.len() >= 6 {
            let sb = &data[..6];
            if sb[..3] == [0x16, 0x03, 0x03] && sb[5] == 0x02 {
                self.remaining_server_hello = (((sb[3] as i32) << 8) | sb[4] as i32) + 5;
                self.is_tls12_or_above = true;
                self.is_tls = true;
                if data.len() >= 79 && self.remaining_server_hello >= 79 {
                    let sid_len = data[43] as usize;
                    let off = 44 + sid_len;
                    if off + 2 <= data.len() {
                        self.cipher = u16::from_be_bytes([data[off], data[off + 1]]);
                    }
                }
            } else if sb[..2] == [0x16, 0x03] && sb[5] == 0x01 {
                self.is_tls = true;
            }
        }
        if self.remaining_server_hello > 0 {
            let end = (self.remaining_server_hello as usize).min(data.len());
            self.remaining_server_hello -= data.len() as i32;
            let probe = &data[..end];
            let tls13 = probe
                .windows(6)
                .any(|w| w == [0x00, 0x2b, 0x00, 0x02, 0x03, 0x04]);
            if tls13 {
                if self.cipher != 0x1305 {
                    self.enable_xtls = true;
                }
                self.packet_to_filter = 0;
            } else if self.remaining_server_hello <= 0 {
                self.packet_to_filter = 0;
            }
        }
    }

    /// 上行编码:把一块明文封装成一帧或多帧(块过大时按 8171 字节切分)。
    /// `switch_after` 为真表示本批最后一帧携带 Direct,外层 TLS 冲刷后切裸 TCP。
    pub(crate) fn encode_write(&mut self, data: &[u8], out: &mut Vec<u8>, switch_after: &mut bool) {
        if data.is_empty() {
            return;
        }
        if self.packet_to_filter > 0 {
            self.filter_tls(data);
        }
        let mut pos = 0usize;
        while pos < data.len() {
            let end = (pos + VISION_WRITE_CHUNK).min(data.len());
            let chunk = &data[pos..end];
            pos = end;
            if self.out_is_padding {
                let is_complete = is_complete_record(chunk);
                let long_padding = self.is_tls;
                if self.is_tls
                    && chunk.len() >= 6
                    && chunk.starts_with(&[0x17, 0x03, 0x03])
                    && is_complete
                {
                    let command = if self.enable_xtls { 2 } else { 1 };
                    if self.enable_xtls {
                        *switch_after = true;
                    }
                    self.emit_frame(chunk, command, true, out);
                    self.out_is_padding = false;
                } else if !self.is_tls12_or_above && self.packet_to_filter <= 1 {
                    self.out_is_padding = false;
                    self.emit_frame(chunk, 1, long_padding, out);
                } else {
                    self.emit_frame(chunk, 0, long_padding, out);
                }
            } else {
                out.extend_from_slice(chunk);
            }
        }
    }

    fn emit_frame(&mut self, content: &[u8], command: u8, long_padding: bool, out: &mut Vec<u8>) {
        let content_len = content.len();
        let mut padding_len = if content_len < VISION_LONG_THRESHOLD && long_padding {
            rand::thread_rng().gen_range(0..VISION_LONG_RANGE) as usize + VISION_LONG_BASE
                - content_len
        } else {
            rand::thread_rng().gen_range(0..VISION_SHORT_RANGE) as usize
        };
        let max_pad = VISION_MAX_BUFFER
            .saturating_sub(VISION_FRAME_OVERHEAD)
            .saturating_sub(content_len);
        if padding_len > max_pad {
            padding_len = max_pad;
        }
        if self.write_uuid_pending {
            out.extend_from_slice(&self.uuid);
            self.write_uuid_pending = false;
        }
        out.push(command);
        out.extend_from_slice(&(content_len as u16).to_be_bytes());
        out.extend_from_slice(&(padding_len as u16).to_be_bytes());
        out.extend_from_slice(content);
        out.resize(out.len() + padding_len, 0);
    }

    /// 下行解码:按 XtlsUnpadding 状态机剥离帧头与填充,返回是否收到 Direct。
    pub(crate) fn unpad(&mut self, input: &[u8], out: &mut Vec<u8>) -> bool {
        if input.is_empty() {
            return false;
        }
        let mut i = 0usize;
        if self.out_rem_cmd == -1 && self.out_rem_content == -1 && self.out_rem_padding == -1 {
            if input.len() >= 21 && input[..16] == self.uuid {
                i = 16;
                self.out_rem_cmd = 5;
            } else {
                out.extend_from_slice(input);
                return false;
            }
        }
        let mut direct = false;
        while i < input.len() {
            if self.out_rem_cmd > 0 {
                let b = input[i];
                i += 1;
                match self.out_rem_cmd {
                    5 => self.out_current_cmd = b,
                    4 => self.out_rem_content = (b as i32) << 8,
                    3 => self.out_rem_content |= b as i32,
                    2 => self.out_rem_padding = (b as i32) << 8,
                    1 => self.out_rem_padding |= b as i32,
                    _ => {}
                }
                self.out_rem_cmd -= 1;
            } else if self.out_rem_content > 0 {
                let n = (self.out_rem_content as usize).min(input.len() - i);
                out.extend_from_slice(&input[i..i + n]);
                i += n;
                self.out_rem_content -= n as i32;
            } else if self.out_rem_padding > 0 {
                let n = (self.out_rem_padding as usize).min(input.len() - i);
                i += n;
                self.out_rem_padding -= n as i32;
            } else {
                // 头部刚读完且 content/padding 均为 0:交给下方的块完成判定
                self.out_rem_cmd = 0;
            }
            if self.out_rem_cmd <= 0 && self.out_rem_content <= 0 && self.out_rem_padding <= 0 {
                if self.out_current_cmd == 0 {
                    self.out_rem_cmd = 5;
                } else {
                    self.out_rem_cmd = -1;
                    self.out_rem_content = -1;
                    self.out_rem_padding = -1;
                    if i < input.len() {
                        out.extend_from_slice(&input[i..]);
                    }
                    if self.out_current_cmd == 2 {
                        direct = true;
                    }
                    break;
                }
            }
        }
        if self.out_rem_content > 0 || self.out_rem_padding > 0 || self.out_current_cmd == 0 {
            self.out_within_padding = true;
        } else if self.out_current_cmd == 1 {
            self.out_within_padding = false;
        } else if self.out_current_cmd == 2 {
            self.out_within_padding = false;
            direct = true;
        }
        direct
    }

    /// 读方向处理一个已解密块:按需解包 + 过滤。
    pub(crate) fn process_read(&mut self, chunk: &[u8], out: &mut Vec<u8>) -> bool {
        if self.out_within_padding || self.packet_to_filter > 0 {
            let direct = self.unpad(chunk, out);
            if !out.is_empty() && self.packet_to_filter > 0 {
                self.filter_tls(out);
            }
            return direct;
        }
        out.extend_from_slice(chunk);
        false
    }
}

/// IsCompleteRecord:整块必须恰好由完整的 TLS 应用数据记录(0x17 0x03 0x03)组成。
pub(crate) fn is_complete_record(data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    let mut i = 0usize;
    let total = data.len();
    let mut header_left = 5usize;
    let mut record_len = 0usize;
    while i < total {
        if header_left > 0 {
            let b = data[i];
            i += 1;
            match header_left {
                5 => {
                    if b != 0x17 {
                        return false;
                    }
                }
                4 => {
                    if b != 0x03 {
                        return false;
                    }
                }
                3 => {
                    if b != 0x03 {
                        return false;
                    }
                }
                2 => record_len = (b as usize) << 8,
                1 => record_len |= b as usize,
                _ => {}
            }
            header_left -= 1;
        } else if record_len > 0 {
            let remaining = total - i;
            if remaining < record_len {
                return false;
            }
            i += record_len;
            record_len = 0;
            header_left = 5;
        } else {
            return false;
        }
    }
    header_left == 5 && record_len == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn bounded_io_never_reads_past_record_boundary() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let writer = tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
            // 两条"记录"紧挨着,外加一段裸字节
            s.write_all(&[0x16, 0x03, 0x03, 0x00, 0x03, b'a', b'b', b'c'])
                .await
                .unwrap();
            s.write_all(&[0x17, 0x03, 0x03, 0x00, 0x02, b'd', b'e'])
                .await
                .unwrap();
            s.write_all(&[0xaa, 0xbb]).await.unwrap();
            s.flush().await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        });
        let (sock, _) = listener.accept().await.unwrap();
        let (rd, wr) = sock.into_split();
        let mut bounded = BoundedIo::new(rd, wr);
        let mut got = Vec::new();
        let mut buf = [0u8; 16];
        loop {
            let n = bounded.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            got.extend_from_slice(&buf[..n]);
            if got.len() >= 13 {
                break;
            }
        }
        assert_eq!(&got[..8], &[0x16, 0x03, 0x03, 0x00, 0x03, b'a', b'b', b'c']);
        assert_eq!(&got[8..], &[0x17, 0x03, 0x03, 0x00, 0x02, b'd', b'e']);
        writer.await.unwrap();
    }
}

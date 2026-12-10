//! lib/smtp.mjs — 微型 SMTP 收件池(仅 DET;lettre 明文投递对接)。
//! 用途:验证码/换绑/重置邮件在 API 级测试中可消费 —— 落入信箱后按收件人提取验证码。

import net from 'node:net';

export class SmtpSink {
  constructor() {
    this.messages = []; // {from, to[], data}
    this.server = null;
    this.port = null;
  }
  start() {
    return new Promise((resolve) => {
      this.server = net.createServer((socket) => {
        let inData = false;
        let buf = '';
        let from = '';
        const to = [];
        let dataBuf = '';
        const send = (s) => socket.write(s + '\r\n');
        send('220 mock ESMTP ready');
        socket.on('data', (chunk) => {
          buf += chunk.toString('utf8');
          let idx;
          while ((idx = buf.indexOf('\r\n')) >= 0) {
            const line = buf.slice(0, idx);
            buf = buf.slice(idx + 2);
            if (inData) {
              if (line === '.') {
                this.messages.push({ from, to: [...to], data: dataBuf });
                dataBuf = '';
                inData = false;
                send('250 OK queued');
              } else {
                dataBuf += line + '\n';
              }
              continue;
            }
            const cmd = line.toUpperCase();
            if (cmd.startsWith('EHLO') || cmd.startsWith('HELO')) {
              socket.write('250-mock\r\n250-8BITMIME\r\n250-SIZE 52428800\r\n250-AUTH PLAIN LOGIN\r\n250 OK\r\n');
            } else if (cmd.startsWith('AUTH')) {
              send('235 2.7.0 Authentication successful');
            } else if (cmd.startsWith('MAIL FROM')) {
              from = line.slice(10).trim();
              send('250 OK');
            } else if (cmd.startsWith('RCPT TO')) {
              to.push(line.slice(8).trim());
              send('250 OK');
            } else if (cmd.startsWith('DATA')) {
              inData = true;
              send('354 End data with <CR><LF>.<CR><LF>');
            } else if (cmd.startsWith('QUIT')) {
              send('221 Bye');
              socket.end();
            } else if (cmd.startsWith('RSET') || cmd.startsWith('NOOP')) {
              send('250 OK');
            } else {
              send('250 OK');
            }
          }
        });
        socket.on('error', () => {});
      });
      this.server.listen(0, '127.0.0.1', () => {
        this.port = this.server.address().port;
        resolve(this.port);
      });
    });
  }
  stop() {
    if (this.server) this.server.close();
  }
  /** 最近一封投给 toAddr(包含匹配)的信件;可带 purpose 文本过滤。 */
  lastTo(toAddr) {
    const hits = this.messages.filter((m) => m.to.some((t) => t.includes(toAddr)));
    return hits[hits.length - 1];
  }
  /** 从信件正文提取验证码(按 settings code_length;默认 6 位数字)。 */
  static extractCode(message, len = 6) {
    if (!message) return null;
    const re = new RegExp(`\\b\\d{${len}}\\b`);
    const m = message.data.match(re);
    return m ? m[0] : null;
  }
}

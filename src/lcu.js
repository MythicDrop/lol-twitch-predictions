// League Client (LCU) access: find the running client's local API port and
// password, then read gameflow phase / session / end-of-game stats over HTTPS.
//
// The LCU only listens on 127.0.0.1 with a self-signed cert, so we turn off
// cert verification for that loopback connection only.

import { execFile } from 'node:child_process';
import { readFileSync } from 'node:fs';
import https from 'node:https';
import path from 'node:path';

/** Parse `LeagueClient:<pid>:<port>:<password>:<protocol>`. */
export function parseLockfile(raw) {
  const parts = String(raw).trim().split(':');
  if (parts.length < 5) return null;
  const [, pid, port, ...rest] = parts;
  rest.pop(); // protocol
  const password = rest.join(':');
  const out = { pid: Number(pid), port: Number(port), password };
  return Number.isInteger(out.pid) && Number.isInteger(out.port) && password ? out : null;
}

/** Pull --app-port / --remoting-auth-token out of a LeagueClientUx command line. */
export function parseCommandLine(cmd) {
  const port = /--app-port=(\d+)/.exec(cmd)?.[1];
  const password = /--remoting-auth-token=([^\s"]+)/.exec(cmd)?.[1];
  return port && password ? { port: Number(port), password } : null;
}

function run(file, args) {
  return new Promise((res) => {
    execFile(file, args, { windowsHide: true, maxBuffer: 4 * 1024 * 1024 }, (err, stdout) =>
      res(err ? '' : stdout),
    );
  });
}

async function fromProcess() {
  let out = '';
  if (process.platform === 'win32') {
    out = await run('powershell.exe', [
      '-NoProfile',
      '-Command',
      "Get-CimInstance Win32_Process -Filter \"Name='LeagueClientUx.exe'\" | Select-Object -ExpandProperty CommandLine",
    ]);
  } else {
    out = await run('ps', ['-A', '-o', 'args=']);
  }
  for (const line of out.split(/\r?\n/)) {
    if (!line.includes('LeagueClientUx')) continue;
    const creds = parseCommandLine(line);
    if (creds) return creds;
  }
  return null;
}

function pidAlive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return e.code === 'EPERM';
  }
}

function lockfilePaths(extra) {
  const paths = [
    'C:\\Riot Games\\League of Legends\\lockfile',
    'C:\\Program Files\\Riot Games\\League of Legends\\lockfile',
    'C:\\Program Files (x86)\\Riot Games\\League of Legends\\lockfile',
    '/Applications/League of Legends.app/Contents/LoL/lockfile',
  ];
  if (process.env.LOCALAPPDATA) {
    paths.push(path.join(process.env.LOCALAPPDATA, 'Riot Games', 'League of Legends', 'lockfile'));
  }
  if (extra) paths.unshift(path.join(extra, 'lockfile'));
  return paths;
}

function fromLockfile(installDir) {
  for (const p of lockfilePaths(installDir)) {
    let lf;
    try {
      lf = parseLockfile(readFileSync(p, 'utf8'));
    } catch {
      continue;
    }
    // An unclean exit leaves the lockfile behind — ignore it if the PID is dead.
    if (lf && pidAlive(lf.pid)) return { port: lf.port, password: lf.password };
  }
  return null;
}

/** Find credentials: process command line first (any install path), lockfile fallback. */
export async function discover({ installDir } = {}) {
  return (await fromProcess()) ?? fromLockfile(installDir);
}

const loopbackAgent = new https.Agent({ rejectUnauthorized: false });

/** A tiny LCU HTTP client bound to one client launch's credentials. */
export class LcuClient {
  constructor({ port, password }) {
    this.port = port;
    this.auth = 'Basic ' + Buffer.from(`riot:${password}`).toString('base64');
  }

  get(pathname) {
    return new Promise((res, rej) => {
      const req = https.request(
        {
          host: '127.0.0.1',
          port: this.port,
          path: pathname,
          method: 'GET',
          agent: loopbackAgent,
          headers: { Authorization: this.auth, Accept: 'application/json' },
          timeout: 5000,
        },
        (r) => {
          let body = '';
          r.setEncoding('utf8');
          r.on('data', (c) => (body += c));
          r.on('end', () => {
            if (r.statusCode < 200 || r.statusCode >= 300) {
              return rej(new Error(`LCU ${pathname} → ${r.statusCode}`));
            }
            try {
              res(JSON.parse(body));
            } catch (e) {
              rej(e);
            }
          });
        },
      );
      req.on('timeout', () => req.destroy(new Error('LCU request timed out')));
      req.on('error', rej);
      req.end();
    });
  }

  phase() {
    return this.get('/lol-gameflow/v1/gameflow-phase'); // a bare JSON string
  }
  session() {
    return this.get('/lol-gameflow/v1/session');
  }
  eog() {
    return this.get('/lol-end-of-game/v1/eog-stats-block');
  }
}

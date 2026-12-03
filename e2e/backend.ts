import {spawn,execFileSync, type ChildProcess} from 'node:child_process';
import {createServer, request as forward, type Server} from 'node:http';
import {createServer as tlsServer} from 'node:https';
import {chmodSync, mkdtempSync, readFileSync, rmdirSync} from 'node:fs';
import {createConnection, createServer as socketServer, type Socket} from 'node:net';
import {join} from 'node:path';
import {createInterface} from 'node:readline';
import {once} from 'node:events';

export type ConsoleFixture = {origin:string; nextCode:()=>Promise<string>};
type Slot = 'primary' | 'secondary';
type Outcome = 'accepted' | 'unavailable' | 'unknown';
export type IdentityOutcomes = Record<Slot, Outcome>;
type Submission = { code: string; transport: 'form' | 'json' | 'fake' };
export type IdentityFixture = { origin: string; takeSubmission(slot: Slot): Submission | undefined };
type PendingFixture = { sameAccount: boolean; state: 'pending'; generation: number; previousGeneration: number;
  deadline: number; acceptedAt: number; restoreAt: number; sessionBExpiresAt: number };
export type RestoreFixture = IdentityFixture & {
  beginDeletion(a: string, b: string): Promise<PendingFixture>;
  advanceToRestore(): Promise<void>;
  restoredSameAccount(bearer: string): Promise<boolean>;
};
type RestoreControl = Pick<RestoreFixture, 'beginDeletion' | 'advanceToRestore' | 'restoredSameAccount'>;

function acknowledge(res: import('node:http').ServerResponse, outcome: Outcome, success: string) {
  res.writeHead(outcome === 'unavailable' ? 503 : 200, { 'content-type': 'application/json' });
  res.end(outcome === 'accepted' ? success : '');
}
async function listen(server:Server, port=0) {
  server.listen(port,'127.0.0.1'); await once(server,'listening');
  return (server.address() as {port:number}).port;
}

async function freshRuntimeUrl(home:string) {
  const socket=createConnection(join(home,'allocate.sock'));
  let name='';
  try {
    for await(const chunk of socket) name+=chunk.toString('ascii');
  } finally { socket.destroy(); }
  if(!/^tankhor_browser_[0-9a-f]{32}$/.test(name)) throw Error('test database allocation failed');
  return readFileSync(join(home,'runtime'),'utf8')+name;
}

export async function withConsole(project:string, use:(value:ConsoleFixture, restore?: RestoreControl)=>Promise<void>, fakeEligibility:string,
  identity?: { outcomes: IdentityOutcomes; submissions: Record<Slot, Submission[]>; restore?: boolean }) {
  if (process.env.E2E_PROJECT !== project || !process.env.E2E_APP) throw Error('use python3 e2e/run-backend.py fake|real');
  const children:ChildProcess[]=[], servers:Server[]=[];
  const app=process.env.E2E_APP, home=process.env.HOME!;
  let endpoint='';
  const codes:string[]=[];
  const captureClients = new Set<Socket>();
  let capture: ReturnType<typeof socketServer> | undefined;
  let captureDir: string | undefined;
  const env:NodeJS.ProcessEnv={PATH:process.env.PATH,TANKHOR_ENV:'development',TANKHOR_ADAPTERS:project,
    TANKHOR_HTTP_BIND:'127.0.0.1:0',TANKHOR_HTTP_MAX_BODY_BYTES:'65536',TANKHOR_HTTP_MAX_INFLIGHT:'16'};
  try {
    let origin='';
    if(project==='fake') Object.assign(env,{TANKHOR_LOCAL_FIXTURE:fakeEligibility,TANKHOR_FIXTURE_OPERATOR_ID:'019a53a0-0000-7000-8000-000000000099'});
    if (project === 'fake' && identity) {
      captureDir = mkdtempSync(join(home, 'sms-'));
      const path = join(captureDir, 'capture');
      capture = socketServer({ allowHalfOpen: true }, (socket) => {
        captureClients.add(socket);
        let frame = '';
        socket.on('data', (chunk) => {
          frame += chunk.toString('ascii');
          if (frame.length > 7) socket.destroy();
        });
        socket.on('end', () => {
          if (/^[PS]\d{6}$/.test(frame)) {
            const slot = frame[0] === 'P' ? 'primary' : 'secondary';
            identity.submissions[slot].push({ code: frame.slice(1), transport: 'fake' });
            socket.end('1');
          } else {
            socket.destroy();
          }
        });
        socket.on('error', () => socket.destroy());
        socket.on('close', () => captureClients.delete(socket));
      });
      capture.listen(path);
      await once(capture, 'listening');
      chmodSync(path, 0o600);
      Object.assign(env, {
        TANKHOR_FIXTURE_IDENTITY_SOCKET: path,
        TANKHOR_FIXTURE_IDENTITY_PRIMARY: identity.outcomes.primary,
        TANKHOR_FIXTURE_IDENTITY_SECONDARY: identity.outcomes.secondary,
      });
    }
    let vendor='';
    let smsIr='';
    if(project==='real') {
      const provider=createServer(async(req,res)=>{
        let body='';for await(const part of req){body+=part;if(body.length>2048){res.writeHead(413).end();return;}}
        const fields=new URLSearchParams(body),code=fields.get('token');
        if (identity && req.method === 'POST' && req.url === '/v1/fixture/verify/lookup.json' && fields.get('template') === 'user') {
          if (!/^\+9891200000[1-9][0-9]$/.test(fields.get('receptor') ?? '') || !code || !/^\d{6}$/.test(code)) {
            res.writeHead(400).end();
            return;
          }
          identity.submissions.primary.push({ code, transport: 'form' });
          acknowledge(res, identity.outcomes.primary, '{"return":{"status":200}}');
          return;
        }
        if(req.method!=='POST'||req.url!=='/v1/fixture/verify/lookup.json'||!['+989120000001','+989120000002'].includes(fields.get('receptor')||'')||!code||!/^\d{6}$/.test(code)){res.writeHead(400).end();return;}
        codes.push(code);res.writeHead(200,{'content-type':'application/json'}).end('{"return":{"status":200}}');
      });
      servers.push(provider);vendor='http://127.0.0.1:'+await listen(provider);
      if (identity) {
        const secondary = createServer(async (req, res) => {
          if (req.method !== 'POST' || req.url !== '/v1/send/verify' || req.headers['x-api-key'] !== 'fixture') {
            res.writeHead(400).end();
            return;
          }
          let body = '';
          try {
            for await (const part of req) {
              body += part;
              if (body.length > 2048) { res.writeHead(413).end(); return; }
            }
            const payload = JSON.parse(body);
            const code = payload.parameters?.[0]?.value;
            if (typeof payload.mobile !== 'string' || !/^(?:\+989|09)1200000[1-9][0-9]$/.test(payload.mobile)
                || payload.templateId !== 2 || payload.parameters?.length !== 1
                || payload.parameters[0].name !== 'user_code' || typeof code !== 'string' || !/^\d{6}$/.test(code)) {
              res.writeHead(400).end();
              return;
            }
            identity.submissions.secondary.push({ code, transport: 'json' });
            acknowledge(res, identity.outcomes.secondary, '{"status":1}');
          } catch {
            res.writeHead(400).end();
          }
        });
        servers.push(secondary);
        smsIr = `http://127.0.0.1:${await listen(secondary)}`;
      }
    }
    if(project==='real'||fakeEligibility==='pending-passkey') {
      const proxy=tlsServer({key:readFileSync(join(home,'tls.key')),cert:readFileSync(join(home,'tls.crt'))},(req,res)=>{
        if(!endpoint||!req.url?.startsWith('/')||req.url.startsWith('//')){res.writeHead(400).end();return;}
        const upstream=forward({hostname:'127.0.0.1',port:new URL(endpoint).port,path:req.url,method:req.method,headers:req.headers},r=>{res.writeHead(r.statusCode!,r.headers);r.pipe(res);});
        upstream.on('error',()=>res.writeHead(502).end());req.pipe(upstream);
      });
      servers.push(proxy);
      const port=await listen(proxy,project==='real'?0:443);
      origin=project==='real'?'https://localhost:'+port:'https://console.example.test';
    }
    if(project==='real') {
      Object.assign(env, JSON.parse(readFileSync(join(__dirname, '../crates/app/tests/support/identity-env.json'), 'utf8')));
      Object.assign(env,{DATABASE_URL:await freshRuntimeUrl(home),TANKHOR_AUTH_ENCRYPTION_KEY:'07'.repeat(32),TANKHOR_AUTH_KEY_ID:'fixture',TANKHOR_RP_ID:'localhost',TANKHOR_AUTH_ORIGIN:origin,
         TANKHOR_KAVENEGAR_URL:vendor,TANKHOR_KAVENEGAR_KEY:'fixture',TANKHOR_KAVENEGAR_TEMPLATE:'admin',TANKHOR_SMS_IR_URL:smsIr||vendor,TANKHOR_SMS_IR_KEY:'fixture',TANKHOR_SMS_IR_TEMPLATE:'1',TANKHOR_SMS_IR_PARAMETER:'code',TANKHOR_SMS_TIMEOUT_SECONDS:'3',TANKHOR_OTP_MAX_ATTEMPTS:'3',TANKHOR_OTP_INTAKE_CAPACITY:'16'});
      for(const k of ['OTP','PRIMARY_PROOF','CEREMONY','ENROLLMENT','SESSION_IDLE','SESSION_ABSOLUTE']) env[`TANKHOR_${k}_TTL_SECONDS`]='300';
      for(const k of ['SUBJECT_RATE','ORIGIN_RATE']){env[`TANKHOR_${k}_MAX_ATTEMPTS`]='5';env[`TANKHOR_${k}_WINDOW_SECONDS`]='300';}
      execFileSync(app,['seed-foundation','--system-id','019a53a0-0000-7000-8000-000000000099','--operation-id','019a53a0-0000-7000-8000-000000000098'],{env,timeout:10000,stdio:'ignore'});
      execFileSync(app,['provision-admin','--operator-id','019a53a0-0000-7000-8000-000000000099','--owner-authorized'],{env:{...env,TANKHOR_BOOTSTRAP_PHONE:'+989120000001'},timeout:10000,stdio:'ignore'});
      children.push(spawn(app,['worker'],{env,stdio:'ignore'}));
    }
    const restore = identity?.restore === true;
    if (restore) env.TANKHOR_FIXTURE_RESTORE_PIPE = '1';
    const executable = restore ? process.env.E2E_RESTORE_APP : app;
    if (!executable) throw Error('guarded restore executable unavailable');
    const server=spawn(executable,['serve'],{env,stdio:[restore ? 'pipe' : 'ignore','pipe','ignore']});children.push(server);
    let pending: PendingFixture | undefined;
    let ready = false;
    let requested = false;
    let advanced = false;
    let observationRequested = false;
    let sameAccount: boolean | undefined;
    server.stdin?.on('error', () => {}); // Child exit is observed below without exposing the pipe payload.
    let sequence = fakeEligibility==='pending-passkey' ? 0 : 1;
    createInterface({input:server.stdout!}).on('line',s=>{
      if(/^TANKHOR_LISTENING 127\.0\.0\.1:\d+$/.test(s))endpoint='http://'+s.split(' ')[1];
      if(project==='fake'&&s==='TANKHOR_FIXTURE_WORKER_TURN')codes.push('987'+String(++sequence).padStart(3,'0'));
      if (restore && s.startsWith('TANKHOR_FIXTURE_RESTORE_PENDING ')) {
        try { pending = JSON.parse(s.slice('TANKHOR_FIXTURE_RESTORE_PENDING '.length)); }
        catch { server.kill('SIGKILL'); }
      }
      if (restore && s === 'TANKHOR_FIXTURE_RESTORE_READY') ready = true;
      if (restore && /^TANKHOR_FIXTURE_RESTORE_SAME (true|false)$/.test(s)) sameAccount = s.endsWith(' true');
    });
    async function until(check:()=>boolean,label:string){
      const end=Date.now()+8000;while(!check()){if(children.some(c=>c.exitCode!==null)||Date.now()>end)throw Error(label);await new Promise(r=>setTimeout(r,25));}
    }
    await until(()=>!!endpoint,'Console startup failed');
    const control: RestoreControl | undefined = restore ? {
      async beginDeletion(a, b) {
        if (requested || ![a, b].every((value) => /^[\da-f]{64}$/.test(value))) throw Error('invalid restore fixture input');
        requested = true;
        server.stdin!.write(Buffer.from(a + b, 'hex'));
        await until(() => pending !== undefined, 'guarded restore fixture could not freeze deadline');
        return pending!;
      },
      async advanceToRestore() {
        if (!pending || advanced) throw Error('invalid restore fixture order');
        advanced = true;
        server.stdin!.write('R');
        await until(() => ready, 'guarded restore clock did not advance');
      },
      async restoredSameAccount(bearer) {
        if (!ready || observationRequested || !/^[\da-f]{64}$/.test(bearer)) throw Error('invalid restore observation');
        observationRequested = true;
        server.stdin!.end(Buffer.concat([Buffer.from('A'), Buffer.from(bearer, 'hex')]));
        await until(() => sameAccount !== undefined, 'guarded restore fixture could not observe account');
        return sameAccount!;
      },
    } : undefined;
    await use({origin:origin||endpoint,nextCode:async()=>{await until(()=>codes.length>0,'synthetic SMS timeout');return codes.shift()!;}}, control);
  } finally {
    for(const child of children.reverse())if(child.exitCode===null && !child.signalCode){const done=once(child,'exit');child.kill('SIGKILL');await done;}
    for(const server of servers.reverse())if(server.listening){const done=once(server,'close');server.close();server.closeAllConnections();await done;}
    for (const socket of captureClients) socket.destroy();
    if (capture?.listening) { const done = once(capture, 'close'); capture.close(); await done; }
    if (captureDir) rmdirSync(captureDir);
    codes.length=0;
    if (identity) identity.submissions.primary.length = identity.submissions.secondary.length = 0;
  }
}

export async function withRestore(project: string, use: (value: RestoreFixture) => Promise<void>) {
  const submissions: Record<Slot, Submission[]> = { primary: [], secondary: [] };
  await withConsole(project, async ({ origin }, control) => {
    if (!control) throw Error('guarded restore fixture control missing');
    await use({ origin, takeSubmission: (slot) => submissions[slot].shift(), ...control });
  }, 'enrolled-totp', { outcomes: { primary: 'accepted', secondary: 'accepted' }, submissions, restore: true });
}

export async function withIdentity(project: string, outcomes: IdentityOutcomes, use: (value: IdentityFixture) => Promise<void>) {
  const submissions: Record<Slot, Submission[]> = { primary: [], secondary: [] };
  await withConsole(project, async ({ origin }) => use({
    origin,
    takeSubmission: (slot) => submissions[slot].shift(),
  }), 'enrolled-totp', { outcomes, submissions });
}

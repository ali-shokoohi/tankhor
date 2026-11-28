import {spawn,execFileSync, type ChildProcess} from 'node:child_process';
import {createServer, request as forward, type Server} from 'node:http';
import {createServer as tlsServer} from 'node:https';
import {readFileSync} from 'node:fs';
import {createConnection} from 'node:net';
import {join} from 'node:path';
import {createInterface} from 'node:readline';
import {once} from 'node:events';

export type ConsoleFixture = {origin:string; nextCode:()=>Promise<string>};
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

export async function withConsole(project:string, use:(value:ConsoleFixture)=>Promise<void>, fakeEligibility:string) {
  if (process.env.E2E_PROJECT !== project || !process.env.E2E_APP) throw Error('use python3 e2e/run-backend.py fake|real');
  const children:ChildProcess[]=[], servers:Server[]=[];
  const app=process.env.E2E_APP, home=process.env.HOME!;
  let endpoint='';
  const codes:string[]=[];
  const env:NodeJS.ProcessEnv={PATH:process.env.PATH,TANKHOR_ENV:'development',TANKHOR_ADAPTERS:project,
    TANKHOR_HTTP_BIND:'127.0.0.1:0',TANKHOR_HTTP_MAX_BODY_BYTES:'65536',TANKHOR_HTTP_MAX_INFLIGHT:'16'};
  try {
    let origin='';
    if(project==='fake') Object.assign(env,{TANKHOR_LOCAL_FIXTURE:fakeEligibility,TANKHOR_FIXTURE_OPERATOR_ID:'019a53a0-0000-7000-8000-000000000099'});
    let vendor='';
    if(project==='real') {
      const provider=createServer(async(req,res)=>{
        let body='';for await(const part of req){body+=part;if(body.length>2048){res.writeHead(413).end();return;}}
        const fields=new URLSearchParams(body),code=fields.get('token');
        if(req.method!=='POST'||req.url!=='/v1/fixture/verify/lookup.json'||!['+989120000001','+989120000002'].includes(fields.get('receptor')||'')||!code||!/^\d{6}$/.test(code)){res.writeHead(400).end();return;}
        codes.push(code);res.writeHead(200,{'content-type':'application/json'}).end('{"return":{"status":200}}');
      });
      servers.push(provider);vendor='http://127.0.0.1:'+await listen(provider);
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
      Object.assign(env,{DATABASE_URL:await freshRuntimeUrl(home),TANKHOR_AUTH_ENCRYPTION_KEY:'07'.repeat(32),TANKHOR_AUTH_KEY_ID:'fixture',TANKHOR_RP_ID:'localhost',TANKHOR_AUTH_ORIGIN:origin,
        TANKHOR_KAVENEGAR_URL:vendor,TANKHOR_KAVENEGAR_KEY:'fixture',TANKHOR_KAVENEGAR_TEMPLATE:'admin',TANKHOR_SMS_IR_URL:vendor,TANKHOR_SMS_IR_KEY:'fixture',TANKHOR_SMS_IR_TEMPLATE:'1',TANKHOR_SMS_IR_PARAMETER:'code',TANKHOR_SMS_TIMEOUT_SECONDS:'3',TANKHOR_OTP_MAX_ATTEMPTS:'3',TANKHOR_OTP_INTAKE_CAPACITY:'16'});
      for(const k of ['OTP','PRIMARY_PROOF','CEREMONY','ENROLLMENT','SESSION_IDLE','SESSION_ABSOLUTE']) env[`TANKHOR_${k}_TTL_SECONDS`]='300';
      for(const k of ['SUBJECT_RATE','ORIGIN_RATE']){env[`TANKHOR_${k}_MAX_ATTEMPTS`]='5';env[`TANKHOR_${k}_WINDOW_SECONDS`]='300';}
      execFileSync(app,['seed-foundation','--system-id','019a53a0-0000-7000-8000-000000000099','--operation-id','019a53a0-0000-7000-8000-000000000098'],{env,timeout:10000,stdio:'ignore'});
      execFileSync(app,['provision-admin','--operator-id','019a53a0-0000-7000-8000-000000000099','--owner-authorized'],{env:{...env,TANKHOR_BOOTSTRAP_PHONE:'+989120000001'},timeout:10000,stdio:'ignore'});
      children.push(spawn(app,['worker'],{env,stdio:'ignore'}));
    }
    const server=spawn(app,['serve'],{env,stdio:['ignore','pipe','ignore']});children.push(server);
    let sequence = fakeEligibility==='pending-passkey' ? 0 : 1;
    createInterface({input:server.stdout!}).on('line',s=>{
      if(/^TANKHOR_LISTENING 127\.0\.0\.1:\d+$/.test(s))endpoint='http://'+s.split(' ')[1];
      if(project==='fake'&&s==='TANKHOR_FIXTURE_WORKER_TURN')codes.push('987'+String(++sequence).padStart(3,'0'));
    });
    async function until(check:()=>boolean,label:string){
      const end=Date.now()+8000;while(!check()){if(children.some(c=>c.exitCode!==null)||Date.now()>end)throw Error(label);await new Promise(r=>setTimeout(r,25));}
    }
    await until(()=>!!endpoint,'Console startup failed');
    await use({origin:origin||endpoint,nextCode:async()=>{await until(()=>codes.length>0,'synthetic SMS timeout');return codes.shift()!;}});
  } finally {
    for(const child of children.reverse())if(child.exitCode===null && !child.signalCode){const done=once(child,'exit');child.kill('SIGKILL');await done;}
    for(const server of servers.reverse())if(server.listening){const done=once(server,'close');server.close();server.closeAllConnections();await done;}
    codes.length=0;
  }
}

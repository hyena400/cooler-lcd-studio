import test from "node:test";
import assert from "node:assert/strict";
import worker from "./api/layout.mjs";

const jpeg = Buffer.from([255,216,255,219,0,255,217]);
function send(body=jpeg, ip="test", extra={}) {
  return worker.fetch(new Request("https://example.test/api/layout", {
    method:"POST", body,
    headers:{"content-length":String(body.length),"content-type":"image/jpeg",
             "x-vercel-forwarded-for":ip,...extra}
  }));
}

test("unconfigured service, invalid inputs and methods never call OpenRouter",async t=>{
  const mock=t.mock.method(globalThis,"fetch",()=>{throw new Error()});
  delete process.env.OPENROUTER_API_KEY;
  assert.equal((await send()).status,503);
  process.env.OPENROUTER_API_KEY="test-value";
  assert.equal((await worker.fetch(new Request("https://example.test/api/layout"))).status,405);
  assert.equal((await send(jpeg,"a",{"content-type":"application/json"})).status,415);
  assert.equal((await send(jpeg,"a",{"content-length":"530000"})).status,413);
  assert.equal((await send(Buffer.from("abcd"))).status,400);
  assert.equal(mock.mock.callCount(),0);
});

test("fixed models and request, response allowlist, no secret or upstream error returned",async t=>{
  process.env.OPENROUTER_API_KEY="test-value";
  let payload;
  t.mock.method(globalThis,"fetch",async (url,options)=>{
    assert.equal(url,"https://openrouter.ai/api/v1/chat/completions");
    assert.equal(options.headers.Authorization,"Bearer test-value");
    payload=JSON.parse(options.body);
    return Response.json({choices:[{message:{content:JSON.stringify({
      subject_box:[0.1,0.2,0.5,0.7],primary_color:"#ff1700",secondary_color:"test-value",
      text:"test-value",backdrop:true})}}]});
  });
  const result=await send(jpeg,"b",{model:"custom","authorization":"custom"});
  assert.deepEqual(await result.json(),{subject_box:[0.1,0.2,0.5,0.7],primary_color:"#ff1700",secondary_color:null,backdrop:true});
  assert.ok(payload.models.every(m=>m.endsWith(":free") || m==="openrouter/free"));
  assert.equal(payload.messages.length,1);
  assert.equal(payload.max_tokens,500);
});
test("suppresses arbitrary text and stops repeated calls",async t=>{
  process.env.OPENROUTER_API_KEY="test-value";
  const mock=t.mock.method(globalThis,"fetch",async()=>new Response("test-value",{status:403}));
  for (let i=0;i<4;i++) {
    const response=await send(jpeg,"c");
    assert.equal(response.status,502);
    assert.ok(!(await response.text()).includes("test-value"));
  }
  assert.equal((await send(jpeg,"c")).status,429);
  assert.equal(mock.mock.callCount(),4);
});

test("falls back to spatial grid text analysis when upstream vision returns 503",async t=>{
  const jpegMod = (await import("jpeg-js")).default;
  const raw = Buffer.alloc(16 * 12 * 4, 30);
  for (let i = 0; i < raw.length; i += 4) { raw[i] = 220; raw[i+1] = 80; raw[i+2] = 140; raw[i+3] = 255; }
  const realJpeg = jpegMod.encode({data: raw, width: 16, height: 12}, 80).data;
  process.env.OPENROUTER_API_KEY="test-value";
  let calls = 0;
  t.mock.method(globalThis,"fetch",async (_url, options)=>{
    calls++;
    const body = JSON.parse(options.body);
    if (calls === 1) {
      assert.ok(Array.isArray(body.messages[0].content));
      return new Response('{"error":{"code":503}}', {status: 503});
    }
    assert.equal(typeof body.messages[0].content, "string");
    assert.ok(body.messages[0].content.includes("12x9 grid"));
    return Response.json({choices:[{message:{content:'{"subject_box":[0.3,0.1,0.85,0.9],"primary_color":"#FF5C93","secondary_color":"#38D9F5","backdrop":true}'}}]});
  });
  const res = await send(realJpeg, "fallback-ip");
  assert.equal(res.status, 200);
  assert.equal(calls, 2);
  const data = await res.json();
  assert.deepEqual(data.subject_box, [0.3, 0.1, 0.85, 0.9]);
});

for (const issue of ["timeout", "malformed", "bad gateway"]) {
  test("grid recovery after " + issue, async t => {
    const jpegMod = (await import("jpeg-js")).default;
    const frame = jpegMod.encode({data:Buffer.alloc(16*12*4,128),width:16,height:12}).data;
    process.env.OPENROUTER_API_KEY = "test-value";
    let attempts = 0;
    t.mock.method(globalThis, "fetch", async (_url, options) => {
      attempts++;
      if (attempts === 1) {
        if (issue === "timeout") throw new DOMException("timeout","TimeoutError");
        if (issue === "bad gateway") return new Response("",{status:502});
        return Response.json({choices:[{message:{content:"{bad}"}}]});
      }
      const body = JSON.parse(options.body);
      assert.equal(typeof body.messages[0].content,"string");
      return Response.json({choices:[{message:{content:'{"subject_box":[0.1,0.2,0.7,0.9]}'}}]});
    });
    const res = await send(frame,issue);
    assert.equal(res.status,200);
    assert.equal(attempts,2);
  });
}

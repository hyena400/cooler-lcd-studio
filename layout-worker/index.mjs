const endpoint = "https://cooler-lcd-layout.vercel.app/api/layout";
const fail = status => Response.json({error: status}, {status});

export default {
  async fetch(req, env) {
    if (new URL(req.url).pathname !== "/v1/layout") return fail(404);
    if (req.method !== "POST") return fail(405);
    if (req.headers.get("content-type") !== "image/jpeg") return fail(415);
    const size = Number(req.headers.get("content-length"));
    if (!Number.isInteger(size) || size < 4 || size > 512*1024 || req.headers.has("content-encoding")) return fail(413);
    if (!(await env.PER_IP.limit({key:req.headers.get("cf-connecting-ip") || "unknown"})).success) return fail(429);
    const bytes = new Uint8Array(await req.arrayBuffer());
    if (bytes.length !== size || bytes[0]!==255 || bytes[1]!==216 || bytes[2]!==255
        || bytes.at(-2)!==255 || bytes.at(-1)!==217) return fail(400);
    if (!(await env.SHARED.limit({key:"layout"})).success) return fail(429);
    try {
      const result = await fetch(endpoint, {
        method:"POST", redirect:"manual", signal:AbortSignal.timeout(28000),
        headers:{"Content-Type":"image/jpeg","User-Agent":"Cooler-LCD-Studio/0.2.5"},
        body:bytes
      });
      if (!result.ok) return fail([403,404,415,413,401,422,429,502,504].includes(result.status)?result.status:503);
      const {subject_box,primary_color,secondary_color,backdrop} = await result.json();
      return Response.json({subject_box,primary_color,secondary_color,backdrop}, {headers:{"Cache-Control":"no-store"}});
    } catch { return fail(504); }
  }
};

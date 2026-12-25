"use strict";
const $ = selector => document.querySelector(selector);
const {items, counts, disc} = window.TOBAL;
const records = new Map(items.filter(x => x.group !== undefined).map(x => [x.id, x]));
const categories = ["Characters","Arenas","Images","Music","SFX","Movies","VFX","Motion","Models","Sequences","Other"];
const notes = {
  Characters: "Select a fighter to play its moves and save them as GLB, or to inspect its models, texture sheets and original bundles. Still previews use an estimated pose.",
  Arenas: "Stage previews use available disc textures. Unresolved faces are shaded gray. Some bundles contain textures only.",
  Models: "Individual model bundles, including variants and records with no geometry.",
  Images: "Decoded TIMs and video memory uploads. Select an image to inspect its available palettes.",
  VFX: "Mixed group 4 resources, including effect textures. The original scripts and other blocks are available as binary files.",
  SFX: "Voice samples use the VAG header rate. Bank samples play at 22,050 Hz without instrument pitch changes.",
  Motion: "Raw action and motion data from groups 2, 6 and 7. To see the moves, open a fighter under Characters.",
  Sequences: "PlayStation sequence data. The original sound banks are catalogued separately.",
  Other: "Original resources and unindexed sectors. Record numbers follow the disc's file table."
};
const models = x => [...new Set(x.models || [x.id])].map(id => records.get(id)).filter(r => r?.mesh);
const media = x => /\.(mp4|wav|flac|png)$/i.test(x.file || "");
const preview = x => !!(media(x) || x.images?.length || models(x).length);
const pad = (n, width=4) => String(n).padStart(width,"0");
const label = x => x.fighter !== undefined ? "NO. "+pad(x.fighter,3) : x.id !== undefined ? "#"+pad(x.id) : x.type.toUpperCase();
const ext = x => x.file?.split(".").pop().toUpperCase() || "DATA";
const art = x => x.images || (ext(x)==="PNG" ? [x.file] : []);
function el(tag, text, cls) {
  const n = document.createElement(tag);
  if (text !== undefined) n.textContent = text;
  if (cls) n.className = cls;
  return n;
}
function button(name, click) {
  const b = el("button",name);
  b.type = "button";
  b.onclick = click;
  return b;
}
function image(src) {
  const im = el("img");
  im.loading = "lazy";
  im.alt = "";
  im.src = src;
  return im;
}

// A script per mesh works from file URLs without a local HTTP server.
const meshes = new Map();
window.tobalMesh = (id, data) => meshes.get(id)?.resolve(data);
function meshData(id) {
  if (!meshes.has(id)) {
    const script = el("script");
    let resolve, reject;
    const promise = new Promise((yes,no) => { resolve=yes; reject=no; });
    meshes.set(id,{promise,resolve});
    script.onload = () => script.remove();
    script.onerror = () => { script.remove(); reject(new Error("Missing mesh "+id)); };
    script.src = "models/"+pad(id)+".js";
    document.head.append(script);
  }
  return meshes.get(id).promise;
}

// Texture images stay local. An affine transform maps the three UVs
// directly onto an orthographic triangle, including mirrored tiles.
function tile(ctx, img, points, uv, i, j, k) {
  const [u,v]=uv[i], du=uv[j][0]-u, dv=uv[j][1]-v;
  const su=uv[k][0]-u, sv=uv[k][1]-v, det=du*sv-dv*su;
  if (!det) return false;
  const p=points[i], q=points[j], r=points[k];
  const dx=q[0]-p[0], dy=q[1]-p[1], sx=r[0]-p[0], sy=r[1]-p[1];
  if (Math.abs(dx*sy-sx*dy)<0.01) return true;
  const a=(dx*sv-sx*dv)/det, c=(sx*du-dx*su)/det;
  const b=(dy*sv-sy*dv)/det, d=(sy*du-dy*su)/det;
  ctx.save();
  ctx.beginPath();
  ctx.moveTo(p[0],p[1]); ctx.lineTo(q[0],q[1]); ctx.lineTo(r[0],r[1]);
  ctx.closePath(); ctx.clip();
  ctx.transform(a,b,c,d,p[0]-a*(u+0.5)-c*(v+0.5),p[1]-b*(u+0.5)-d*(v+0.5));
  ctx.drawImage(img,0,0);
  ctx.restore();
  return true;
}
async function materialImages(materials) {
  const images=new Map();
  const files=new Set(materials.filter(Boolean).map(m=>m[0]));
  await Promise.all(Array.from(files,async file=>{
    const img=new Image();
    img.src=file;
    try { await img.decode(); images.set(file,img); }
    catch { /* Preserve the shaded mesh when a local image is missing. */ }
  }));
  return images;
}

async function drawModel(parent, entry, large=false) {
  const canvas = el("canvas");
  parent.replaceChildren(canvas);
  let vertices, faces, materials;
  try { [vertices,faces,materials=[]] = await meshData(entry.id); }
  catch { canvas.replaceWith(el("span","Mesh unavailable")); return; }
  const images=await materialImages(materials);
  if (!canvas.isConnected) return;
  canvas.setAttribute("aria-label",entry.name+(images.size?" · textured geometry":" · untextured geometry"));
  const ctx = canvas.getContext("2d");
  const stage = entry.type==="Arenas";
  let yaw = stage ? -0.66 : Math.PI+0.42, pitch = stage ? 0.63 : 0.08, zoom = 1;
  const lo = [Infinity,Infinity,Infinity], hi = lo.map(v=>-v);
  for (const v of vertices) v.forEach((a,i)=>{lo[i]=Math.min(a,lo[i]); hi[i]=Math.max(a,hi[i]);});
  const center = hi.map((a,i)=>(a+lo[i])/2);
  const points = vertices.map(v=>v.map((a,i)=>a-center[i]));
  const extent = Math.max(1,...hi.map((a,i)=>a-lo[i]));
  function render() {
    const w=canvas.width, h=canvas.height;
    const scale=zoom * Math.min(w,h) * (stage ? 0.72 : large ? 0.81 : 0.9) / extent;
    const a=Math.cos(yaw), b=Math.sin(yaw), c=Math.cos(pitch), d=Math.sin(pitch);
    const projected=points.map(([x,y,z])=>{
      const u=z*a-x*b;
      return [w/2+(x*a+z*b)*scale,h/2-(y*c-u*d)*scale,(u*c+y*d)*scale];
    });
    const ordered=faces.map((face,i)=>[face,face.reduce((z,i)=>z+projected[i][2],0)/face.length,materials[i]]).sort((a,b)=>a[1]-b[1]);
    ctx.clearRect(0,0,w,h);
    ctx.lineWidth=0.65;
    ctx.imageSmoothingEnabled=false;
    for (const [face,,material] of ordered) {
      const corners=face.map(i=>projected[i]);
      const img=material && images.get(material[0]);
      if (img && tile(ctx,img,corners,material[1],0,1,2) &&
          (face.length===3 || tile(ctx,img,corners,material[1],0,2,3))) continue;
      const [p,q,r]=corners;
      const [x,y,z]=q.map((v,i)=>v-p[i]), [u,v,t]=r.map((f,i)=>f-p[i]);
      const nx=y*t-z*v, ny=z*u-x*t, nz=x*v-y*u;
      const light=(-0.35*nx-0.72*ny+0.58*nz)*Math.sign(nz)/(Math.hypot(nx,ny,nz)||1);
      ctx.beginPath();
      for (const i of face) ctx.lineTo(projected[i][0],projected[i][1]);
      ctx.closePath();
      ctx.fillStyle="hsl(195 16% "+(51+light*41)+"%)";
      ctx.strokeStyle=ctx.fillStyle;
      ctx.fill(); ctx.stroke();
    }
    canvas.dataset.ready="true";
  }
  function size() {
    canvas.width=Math.max(1,Math.round(parent.clientWidth*2));
    canvas.height=Math.max(1,Math.round(parent.clientHeight*2));
    render();
  }
  size();
  if (!large) return;
  parent.append(Object.assign(el("div","Drag to rotate  ·  Scroll to zoom  ·  Double-click to reset"),{id:"hint"}));
  let last;
  canvas.onpointerdown=e=>{canvas.setPointerCapture(e.pointerId);last=[e.clientX,e.clientY];};
  canvas.onlostpointercapture=()=>{last=null;};
  canvas.onpointermove=e=>{
    if (!last) return;
    yaw+=(e.clientX-last[0])*0.012;
    pitch=Math.max(-1.56,Math.min(1.56,pitch+(e.clientY-last[1])*0.012));
    last=[e.clientX,e.clientY]; render();
  };
  canvas.onwheel=e=>{e.preventDefault();zoom=Math.max(0.3,Math.min(6,zoom*Math.exp(-e.deltaY*0.001)));render();};
  canvas.ondblclick=()=>{yaw=stage?-0.66:Math.PI+0.42;pitch=stage?0.63:0.08;zoom=1;size();};
  canvas.tabIndex=0;
  canvas.onkeydown=e=>{
    if (!["ArrowLeft","ArrowRight","ArrowUp","ArrowDown","+","-"].includes(e.key)) return;
    e.preventDefault(); e.stopPropagation();
    if (e.key==="ArrowLeft" || e.key==="ArrowRight") yaw+=e.key==="ArrowLeft"?-0.15:0.15;
    else if (e.key==="+" || e.key==="-") zoom=Math.max(0.3,Math.min(6,zoom*(e.key==="+"?1.15:0.87)));
    else pitch+=e.key==="ArrowUp"?-0.15:0.15;
    render();
  };
}

let type="Characters", page=0, index=0, filtered=[];
const perPage=24, dialog=$("dialog"), display=$("#display");
function browse(reset=true) {
  if (reset) page=0;
  const q=$("#search").value.trim().toLowerCase();
  filtered=items.filter(x=>x.type===type && (!$("#viewable").checked || preview(x)) &&
    [x.name,label(x),x.file,...(x.models||[])].join(" ").toLowerCase().includes(q));
  const max=Math.max(1,Math.ceil(filtered.length/perPage));
  page=Math.min(max-1,Math.max(0,page));
  $("#title").textContent=type;
  $("#info").textContent=filtered.length.toLocaleString()+" ENTRIES";
  $("#note").textContent=notes[type]||"";
  $("#prev").disabled=page===0;
  $("#next").disabled=page===max-1;
  $("#page").textContent=(page+1)+" / "+max;
  const grid=$("#grid");
  grid.replaceChildren();
  if (!filtered.length) grid.append(el("p","No matches. Clear the search or change the preview filter."));
  const start=page*perPage;
  filtered.slice(start,start+perPage).forEach((entry,k)=>{
    const card=button("",()=>openItem(start+k));
    card.className="card";
    const pane=el("div",undefined,"art");
    card.append(pane,el("b",entry.name),el("small",entry.detail));
    grid.append(card);
    const model=models(entry)[0], img=art(entry)[0];
    if (model) drawModel(pane,model);
    else if (img) pane.append(image(img));
    else pane.append(el("span",media(entry)?"▶ "+ext(entry):"↓ "+ext(entry),"symbol"));
    pane.append(el("span",label(entry),"num"),el("span",model?"3D":img?"PNG":"","format"));
  });
}
function stop() {
  for (const m of display.querySelectorAll("audio,video")) {m.pause(); m.removeAttribute("src"); m.load();}
  display.replaceChildren();
}
function link(file,text) {
  if (!file || !/^[a-z0-9_/-]+\.[a-z0-9]+$/i.test(file)) return;
  const a=el("a",text);
  a.href=file; a.download="";
  $("#links").append(a);
}
function openItem(i) {
  stop(); index=i;
  const entry=filtered[i];
  $("#kind").textContent=type.toUpperCase()+"  /  "+label(entry);
  $("#name").textContent=entry.name;
  $("#meta").textContent=entry.detail+(entry.offset===undefined?"":" · offset 0x"+entry.offset.toString(16).toUpperCase());
  $("#back").disabled=i===0;
  $("#ahead").disabled=i===filtered.length-1;
  for (const id of ["#links","#variants","#thumbs"]) $(id).replaceChildren();
  if (!dialog.open) dialog.showModal();
  $("#details").scrollTop=0;
  function choose(button) {
    for (const b of document.querySelectorAll("#variants button,#thumbs button")) b.setAttribute("aria-pressed",b===button);
    $("#links").replaceChildren();
    stop();
  }
  function files() {
    if (entry.file) link(entry.file,"Save "+ext(entry));
    for (const path of entry.parts||[]) link(path,path.split("/").pop());
  }
  for (const m of models(entry).filter(m => m.motion)) {
    const b=button("▶ Moves · "+pad(m.id),()=>{
      choose(b);
      playMotion(display,m);
      link(m.motion.glb,"GLB · "+m.motion.moves+" moves · "+(m.motion.bytes/1e6).toFixed(1)+" MB");
      files();
    });
    $("#variants").append(b);
  }
  for (const m of models(entry)) {
    const b=button("3D · "+pad(m.id),()=>{
      choose(b);
      drawModel(display,m,true);
      link(m.mesh.obj,"OBJ · "+m.mesh.faces.toLocaleString()+" faces");
      files();
    });
    $("#variants").append(b);
  }
  for (const path of art(entry)) {
    const b=button("",()=>{
      choose(b);
      display.append(image(path));
      if (path!==entry.file) link(path,"Save PNG");
      files();
    });
    b.title=path.split("/").pop();
    b.append(image(path));
    $("#thumbs").append(b);
  }
  const first=$("#variants button,#thumbs button");
  if (first) {first.click();return;}
  if (media(entry)) {
    const player=el(ext(entry)==="MP4"?"video":"audio");
    player.controls=true;
    player.preload="metadata";
    player.src=entry.file;
    display.append(player);
  } else display.append(el("span",entry.fighter===15?"Placeholder slot":"Binary resource","symbol"));
  files();
}
$("#disc").textContent=disc;
for (const c of categories.filter(c=>counts[c])) {
  const b=button(c,()=>{
    type=c; $("#search").value=""; $("#viewable").checked=false;
    for (const n of $("nav").children) n.setAttribute("aria-pressed",n===b);
    browse();
  });
  b.setAttribute("aria-pressed",c===type);
  b.append(el("span",counts[c].toLocaleString()));
  $("nav").append(b);
}
$("#search").oninput=()=>browse();
$("#viewable").onchange=()=>browse();
$("#prev").onclick=()=>{page--;browse(false);window.scrollTo(0,0);};
$("#next").onclick=()=>{page++;browse(false);window.scrollTo(0,0);};
$("#back").onclick=()=>openItem(index-1);
$("#ahead").onclick=()=>openItem(index+1);
$("#close").onclick=()=>dialog.close();
dialog.onclose=stop;
dialog.onkeydown=e=>{
  if (e.target.matches("audio,video")) return;
  if (e.key==="ArrowLeft") $("#back").click();
  if (e.key==="ArrowRight") $("#ahead").click();
};
browse();

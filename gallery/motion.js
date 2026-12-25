"use strict";
// Plays the moves of a fighter from its GLB file. The format is the one src/glb.rs writes: one mesh, one joint for
// each vertex, and a key for every frame of the game, 60 of them in a second.
const motions = new Map();
window.tobalMotion = (id, letters) => motions.get(id)?.resolve(letters);
function motionData(id) {
  if (!motions.has(id)) {
    const script = el("script");
    let resolve, reject;
    const promise = new Promise((yes,no) => { resolve=yes; reject=no; })
      .then(letters => new Blob([Uint8Array.from(atob(letters),c => c.charCodeAt(0))]))
      .then(b => new Response(b.stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer())
      .then(readMotion);
    motions.set(id,{promise,resolve});
    script.onload = () => script.remove();
    script.onerror = () => { script.remove(); motions.delete(id); reject(new Error("Missing motion "+id)); };
    script.src = "motions/"+pad(id)+".js";
    document.head.append(script);
    // (they are large: only keep the last few)
    for (const old of [...motions.keys()].slice(0,-3)) motions.delete(old);
  }
  return motions.get(id).promise;
}
async function readMotion(buffer) {
  const head = new DataView(buffer), length = head.getUint32(12,true);
  const doc = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer,20,length)));
  const start = 28+length;
  const kinds = {5126:Float32Array,5122:Int16Array,5123:Uint16Array};
  const widths = {SCALAR:1,VEC2:2,VEC3:3,VEC4:4,MAT4:16};
  const read = i => {
    const a = doc.accessors[i], view = doc.bufferViews[a.bufferView];
    const at = start+view.byteOffset+(a.byteOffset||0);
    return new kinds[a.componentType](buffer,at,a.count*widths[a.type]);
  };
  const {attributes,indices} = doc.meshes[0].primitives[0];
  const mesh = Object.fromEntries(Object.entries(attributes).map(([k,i]) => [k,read(i)]));
  const view = doc.bufferViews[doc.images[0].bufferView];
  const picture = await createImageBitmap(new Blob([new Uint8Array(buffer,start+view.byteOffset,view.byteLength)],
    {type:"image/png"}),{premultiplyAlpha:"none",colorSpaceConversion:"none"});
  const parents = doc.nodes.map(() => -1);
  doc.nodes.forEach((n,i) => (n.children||[]).forEach(c => { parents[c]=i; }));
  const {joints,inverseBindMatrices} = doc.skins[0];
  return {doc,read,mesh,picture,parents,joints,indices:read(indices),inverse:read(inverseBindMatrices)};
}

// Matrices are 16 numbers, column by column.
function multiply(a, b) {
  const out = new Float32Array(16);
  for (let c=0;c<4;c++) for (let r=0;r<4;r++)
    for (let k=0;k<4;k++) out[c*4+r]+=a[k*4+r]*b[c*4+k];
  return out;
}
function placed({translation:t=[0,0,0],rotation:q=[0,0,0,1],scale:s=[1,1,1]}) {
  const n = Math.hypot(...q)||1, [x,y,z,w] = Array.from(q,v => v/n);
  return new Float32Array([
    (1-2*(y*y+z*z))*s[0],2*(x*y+z*w)*s[0],2*(x*z-y*w)*s[0],0,
    2*(x*y-z*w)*s[1],(1-2*(x*x+z*z))*s[1],2*(y*z+x*w)*s[1],0,
    2*(x*z+y*w)*s[2],2*(y*z-x*w)*s[2],(1-2*(x*x+y*y))*s[2],0,
    t[0],t[1],t[2],1]);
}
/// The mesh at one frame of a move: positions and normals.
function posed(motion, tracks, frame) {
  const {doc,parents,joints,inverse,mesh} = motion;
  const nodes = doc.nodes.map(n => ({...n}));
  for (const {node,path,values,width} of tracks) nodes[node][path]=values.subarray(frame*width,(frame+1)*width);
  const world = [];
  const place = i => world[i] ||= parents[i]<0 ? placed(nodes[i]) : multiply(place(parents[i]),placed(nodes[i]));
  const skin = joints.map((j,i) => multiply(place(j),inverse.subarray(i*16,i*16+16)));
  const {POSITION:p,NORMAL:n,JOINTS_0:bone} = mesh;
  const points = new Float32Array(p.length), normals = new Float32Array(n.length);
  for (let i=0;i<p.length;i+=3) {
    const m = skin[bone[i/3*4]];
    for (let r=0;r<3;r++) {
      points[i+r]=m[r]*p[i]+m[4+r]*p[i+1]+m[8+r]*p[i+2]+m[12+r];
      normals[i+r]=m[r]*n[i]+m[4+r]*n[i+1]+m[8+r]*n[i+2];
    }
  }
  return {points,normals,root:place(joints[0])};
}

const VERTEX = `attribute vec3 position,normal,color; attribute vec2 uv; uniform mat4 view; uniform vec3 light;
varying vec3 tint; varying vec2 at;
void main() {
  gl_Position=view*vec4(position,1.); at=uv;
  float lit=dot(normal,normal)>0. ? 0.62+0.55*max(dot(normalize(normal),light),0.) : 1.;
  tint=pow(color,vec3(1./2.2))*lit;
}`;
const FRAGMENT = `precision mediump float; varying vec3 tint; varying vec2 at; uniform sampler2D sheet;
void main() { vec4 c=texture2D(sheet,at); if (c.a<0.5) discard; gl_FragColor=vec4(c.rgb*tint,1.); }`;
function painter(canvas, motion) {
  const gl = canvas.getContext("webgl",{antialias:true});
  if (!gl) throw new Error("WebGL is not available");
  const program = gl.createProgram();
  for (const [kind,source] of [[gl.VERTEX_SHADER,VERTEX],[gl.FRAGMENT_SHADER,FRAGMENT]]) {
    const shader = gl.createShader(kind);
    gl.shaderSource(shader,source); gl.compileShader(shader); gl.attachShader(program,shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program,gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
  gl.useProgram(program);
  gl.enable(gl.DEPTH_TEST);
  gl.bindTexture(gl.TEXTURE_2D,gl.createTexture());
  gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,motion.picture);
  for (const [name,value] of [["MIN_FILTER",gl.NEAREST],["MAG_FILTER",gl.NEAREST],["WRAP_S",gl.CLAMP_TO_EDGE],["WRAP_T",gl.CLAMP_TO_EDGE]])
    gl.texParameteri(gl.TEXTURE_2D,gl["TEXTURE_"+name],value);
  const buffers = {};
  const fill = (name,width,data) => {
    const at = gl.getAttribLocation(program,name);
    gl.bindBuffer(gl.ARRAY_BUFFER,buffers[name] ||= gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER,data,gl.DYNAMIC_DRAW);
    gl.enableVertexAttribArray(at); gl.vertexAttribPointer(at,width,gl.FLOAT,false,0,0);
  };
  // A floor with a line every half metre shows how far a move goes.
  const lines = [];
  for (let i=-5;i<=5;i++) lines.push(i/2,0,-2.5,i/2,0,2.5,-2.5,0,i/2,2.5,0,i/2);
  const floor = {position:new Float32Array(lines),none:new Float32Array(lines.length),
    color:new Float32Array(lines.length).fill(0.36),uv:new Float32Array(lines.length/3*2).fill(0.002)};
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,gl.createBuffer());
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,motion.indices,gl.STATIC_DRAW);
  return (body,view,low) => {
    gl.viewport(0,low,canvas.width,canvas.height-low);
    gl.clearColor(0,0,0,0); gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
    gl.uniformMatrix4fv(gl.getUniformLocation(program,"view"),false,view);
    gl.uniform3f(gl.getUniformLocation(program,"light"),0.35,0.72,0.6);
    fill("position",3,floor.position); fill("normal",3,floor.none); fill("color",3,floor.color); fill("uv",2,floor.uv);
    gl.drawArrays(gl.LINES,0,lines.length/3);
    const {COLOR_0,TEXCOORD_0} = motion.mesh;
    fill("position",3,body.points); fill("normal",3,body.normals); fill("color",3,COLOR_0); fill("uv",2,TEXCOORD_0);
    gl.drawElements(gl.TRIANGLES,motion.indices.length,gl.UNSIGNED_SHORT,0);
  };
}

async function playMotion(parent, entry) {
  const canvas = el("canvas"), bar = el("div",undefined,"player");
  parent.replaceChildren(el("span","Loading…","symbol"));
  const waiting = parent.firstChild;
  let motion, paint;
  try {
    motion = await motionData(entry.id);
    if (!waiting.isConnected) return;
    paint = painter(canvas,motion);
  } catch (error) { waiting.textContent="Motion unavailable: "+error.message; return; }
  parent.replaceChildren(canvas,bar);
  canvas.setAttribute("aria-label",entry.name+" · moves");
  const {animations} = motion.doc;
  const list = el("select"), time = el("input"), clock = el("span");
  list.setAttribute("aria-label","Move");
  animations.forEach((a,i) => { const o=el("option",a.name); o.value=i; list.append(o); });
  Object.assign(time,{type:"range",min:0,value:0});
  time.setAttribute("aria-label","Frame");
  let tracks, last, frame=0, playing=true, speed=1, yaw=0.9, pitch=0.12, zoom=1, before;
  const choose = i => {
    list.value=(i+animations.length)%animations.length;
    const {channels,samplers} = animations[list.value];
    tracks=channels.map(({sampler,target:{node,path}}) =>
      ({node,path,width:path==="rotation"?4:3,values:motion.read(samplers[sampler].output)}));
    last=tracks[0].values.length/tracks[0].width-1;
    time.max=last; frame=0;
  };
  const step = by => { playing=false; toggle.textContent="▶"; frame=(Math.floor(frame)+by+last+1)%(last+1); };
  const toggle = button("❚❚",() => { playing=!playing; toggle.textContent=playing?"❚❚":"▶"; });
  toggle.setAttribute("aria-label","Play or pause");
  const slow = button("1×",() => { speed=speed===1?0.25:1; slow.textContent=speed===1?"1×":"¼×"; });
  slow.setAttribute("aria-label","Speed");
  const small = (text,label,click) => { const b=button(text,click); b.setAttribute("aria-label",label); return b; };
  bar.append(small("‹","Previous move",() => choose(+list.value-1)),list,small("›","Next move",() => choose(+list.value+1)),
    toggle,small("−1","Frame back",() => step(-1)),time,small("+1","Frame ahead",() => step(1)),clock,slow);
  list.onchange=() => choose(+list.value);
  time.oninput=() => { playing=false; toggle.textContent="▶"; frame=+time.value; };
  // (the arrows belong to the control in use, not to the whole dialog)
  bar.onkeydown=e => e.stopPropagation();
  choose(0);
  // Creatures can be many times as large as a person.
  const tall=motion.mesh.POSITION.reduce((most,v) => Math.max(most,Math.abs(v)),1.5)/1.75;
  const center=[0,0];
  function draw(now) {
    if (!canvas.isConnected) return;
    if (playing) frame=(frame+(now-(before??now))*0.06*speed)%(last+1);
    before=now;
    const tick=Math.min(last,Math.floor(frame));
    if (document.activeElement!==time || playing) time.value=tick;
    clock.textContent=(tick+1)+" / "+(last+1);
    // Everything is above the controls.
    const [w,high,low]=[canvas.clientWidth,canvas.clientHeight,bar.offsetHeight].map(n => Math.round(n*Math.min(2,devicePixelRatio||1)));
    const h=Math.max(1,high-low);
    if (canvas.width!==w || canvas.height!==high) { canvas.width=w; canvas.height=high; }
    const body=posed(motion,tracks,tick);
    // Follow the fighter over the floor.
    center[0]=body.root[12]; center[1]=body.root[14];
    const a=Math.cos(yaw), b=Math.sin(yaw), c=Math.cos(pitch), d=Math.sin(pitch), far=4.1*tall/zoom, f=2.4;
    const look=[a,b*d,b*c,0, 0,c,-d,0, -b,a*d,a*c,0, 0,-0.95*tall*c,0.95*tall*d-far,1];
    const near=0.05, distance=200, wide=Math.max(1,h/Math.max(1,w));
    const lens=[f*h/Math.max(1,w)/wide,0,0,0, 0,f/wide,0,0, 0,0,(distance+near)/(near-distance),-1, 0,0,2*distance*near/(near-distance),0];
    const place=[1,0,0,0, 0,1,0,0, 0,0,1,0, -center[0],0,-center[1],1];
    paint(body,multiply(multiply(lens,look),place),low);
    canvas.dataset.ready="true";
    requestAnimationFrame(draw);
  }
  requestAnimationFrame(draw);
  let drag;
  canvas.onpointerdown=e => { canvas.setPointerCapture(e.pointerId); drag=[e.clientX,e.clientY]; };
  canvas.onlostpointercapture=() => { drag=null; };
  canvas.onpointermove=e => {
    if (!drag) return;
    yaw+=(e.clientX-drag[0])*0.012;
    pitch=Math.max(-0.2,Math.min(1.5,pitch+(e.clientY-drag[1])*0.012));
    drag=[e.clientX,e.clientY];
  };
  canvas.onwheel=e => { e.preventDefault(); zoom=Math.max(0.3,Math.min(6,zoom*Math.exp(-e.deltaY*0.001))); };
  canvas.ondblclick=() => { yaw=0.9; pitch=0.12; zoom=1; };
}

"use strict";

const observatory = (() => {
  const el = (id) => document.getElementById(id);
  const globe = el("planet-globe");
  const globeContext = globe.getContext("2d");
  const earthImage = new Image();
  const curves = new Map();
  let selectedData;
  let earthMode = false;
  let revision = 0;
  let earthTexture;
  let earthUnavailable = false;
  let earthRequested = false;
  let terrain;
  const format = (value, places = 0) => Number(value).toLocaleString("zh-CN", {
    minimumFractionDigits: places, maximumFractionDigits: places,
  });
  const gameLabels = {
    cells: ["游离细胞", "个"],
    organisms: ["多细胞个体", "个"],
    stock: ["可用底物", "量子"],
    work: ["可用功", "量子"],
  };

  function readings(container, rows) {
    const elements = rows.map(([label, value, valid]) => {
      const row = document.createElement("div");
      const term = document.createElement("dt");
      const detail = document.createElement("dd");
      term.textContent = label;
      detail.textContent = value;
      if (valid) detail.className = "valid";
      row.append(term, detail);
      return row;
    });
    el(container).replaceChildren(...elements);
  }

  function noise(x,y,z,seed) {
    const ix=Math.floor(x), iy=Math.floor(y), iz=Math.floor(z);
    const smooth=(v)=>v*v*(3-2*v);
    const sx=smooth(x-ix), sy=smooth(y-iy), sz=smooth(z-iz);
    const lattice=(a,b,c)=>{
      let word=Math.imul(a,73856093)^Math.imul(b,19349663)^Math.imul(c,83492791)^seed;
      word=Math.imul(word^(word>>>16),2246822519);
      return ((word^(word>>>13))>>>0)/4294967295;
    };
    const mix=(a,b,t)=>a+(b-a)*t;
    const row=(b,c)=>mix(lattice(ix,b,c),lattice(ix+1,b,c),sx);
    return mix(mix(row(iy,iz),row(iy+1,iz),sy),mix(row(iy,iz+1),row(iy+1,iz+1),sy),sz);
  }

  // A spherical texture and normal map, reused as the lighting changes.
  function surface(seed, reference, temperature) {
    const key = reference ? "earth" : seed;
    if (terrain?.key === key && terrain.texture === earthTexture) return terrain;
    const radius = 108;
    const normals = [];
    const pixels = [];
    const cold = temperature < 235;
    const centerX = globe.width / 2;
    const centerY = globe.height / 2;
    const tex = reference ? earthTexture : undefined;
    for (let y = Math.floor(centerY-radius); y <= centerY+radius; y++) {
      for (let x = Math.floor(centerX-radius); x <= centerX+radius; x++) {
        const nx = (x-centerX)/radius;
        const ny = (centerY-y)/radius;
        const distance = nx*nx+ny*ny;
        if (distance>1) continue;
        const nz = Math.sqrt(1-distance);
        const lon = Math.atan2(nx,nz)+0.55;
        const lat = Math.asin(ny);
        let r,g,b;
        if (tex) {
          const col = Math.floor(((lon/(Math.PI*2)+1.5)%1)*tex.width);
          const row = Math.min(tex.height-1,Math.floor((0.5-lat/Math.PI)*tex.height));
          const index = (row*tex.width+col)*4;
          [r,g,b]=[tex.data[index],tex.data[index+1],tex.data[index+2]];
        } else {
          const broad=noise(nx*4,ny*4,nz*4,seed);
          const rock=noise(nx*13,ny*13,nz*13,seed);
          const grain=noise(nx*45,ny*45,nz*45,seed);
          const height=0.61*broad+0.29*rock+0.10*grain;
          const brightness=0.43+0.98*height;
          const tint=Math.max(0,(broad-0.44)*2);
          const palette=reference||cold?[104,134,153]:[159,122,95];
          [r,g,b]=palette.map((value,i)=>value*brightness+tint*[30,22,13][i]);
        }
        normals.push(nx,ny,nz);
        pixels.push((y*globe.width+x)*4,r,g,b);
      }
    }
    terrain={key,texture:earthTexture,normals:new Float32Array(normals),pixels:new Uint32Array(pixels)};
    return terrain;
  }

  function drawGlobe(reading) {
    const {orbit,point} = reading;
    // Mean-distance temperature selects an illustrative terrain color. It does not repaint
    // a planet as its orbital phase changes.
    const tintTemperature = point.equilibrium_k*Math.sqrt(point.distance_au/orbit.semi_major_au);
    const map = surface(orbit.texture_seed,earthMode,tintTemperature);
    const frame = globeContext.createImageData(globe.width,globe.height);
    const [sx,sy,sz] = point.light;
    for (let i=0,n=0;i<map.pixels.length;i+=4,n+=3) {
      const dot=map.normals[n]*sx+map.normals[n+1]*sy+map.normals[n+2]*sz;
      const exposure=0.075+0.925*Math.sqrt(Math.max(0,dot));
      const offset=map.pixels[i];
      frame.data[offset]=exposure*map.pixels[i+1];
      frame.data[offset+1]=exposure*map.pixels[i+2];
      frame.data[offset+2]=exposure*map.pixels[i+3];
      frame.data[offset+3]=255;
    }
    globeContext.clearRect(0,0,globe.width,globe.height);
    globeContext.putImageData(frame,0,0);
    globe.ariaLabel=earthMode?"地球参照的模拟光照":"当前天体的球面光照";
    el("globe-caption").textContent=earthMode
      ? earthTexture ? "NASA Blue Marble · 2004 年 8 月地表合成影像"
        : earthUnavailable ? "地表影像读取失败 · 当前显示球面示意" : "正在加载 NASA 地球纹理"
      : "生成地表纹理 · 明暗交界由恒星方向计算";
  }

  function graph(canvas, points, {color, unit, marker, integer = false} = {}) {
    const ctx=canvas.getContext("2d");
    const {width:w,height:h}=canvas;
    ctx.clearRect(0,0,w,h);
    if (!points.length) return;
    const xs=points.map((p)=>p[0]);
    const ys=points.map((p)=>p[1]);
    const left=55, right=w-18, top=16, bottom=h-30;
    let minX=Math.min(...xs), maxX=Math.max(...xs);
    let minY=Math.min(...ys), maxY=Math.max(...ys);
    if (minX===maxX) {minX-=0.5;maxX+=0.5;}
    if (integer) {
      minY=0;
      maxY=Math.max(1,maxY);
    } else if (maxY-minY<1) {
      minY-=0.5;
      maxY+=0.5;
    }
    const fx=(v)=>left+(v-minX)/(maxX-minX)*(right-left);
    const fy=(v)=>bottom-(v-minY)/(maxY-minY)*(bottom-top);
    ctx.font="12px system-ui";
    ctx.textBaseline="middle";
    ctx.strokeStyle="#293a51";
    ctx.fillStyle="#a7b8cd";
    for (let i=0;i<=2;i++) {
      const value=minY+(maxY-minY)*i/2;
      const y=fy(value);
      ctx.beginPath();ctx.moveTo(left,y);ctx.lineTo(right,y);ctx.stroke();
      ctx.textAlign="right";ctx.fillText(format(value,integer && !Number.isInteger(value)?1:0),left-7,y);
    }
    ctx.textAlign="left";ctx.fillText(unit,left,bottom+17);
    ctx.textAlign="right";ctx.fillText(format(xs.at(-1)),right,bottom+17);
    if (xs[0]!==xs.at(-1)) {
      ctx.textAlign="center";ctx.fillText(format(xs[0]),left+35,bottom+17);
    }
    ctx.beginPath();
    points.forEach(([x,y],i)=> {
      if (i===0) ctx.moveTo(fx(x),fy(y));
      else ctx.lineTo(fx(x),fy(y));
    });
    ctx.strokeStyle=color;
    ctx.lineWidth=integer?1:2;
    if (integer) ctx.setLineDash([3,5]);
    ctx.stroke();
    ctx.setLineDash([]);
    if (integer) {
      ctx.fillStyle=color;
      for (const [x,y] of points) {ctx.beginPath();ctx.arc(fx(x),fy(y),2,0,Math.PI*2);ctx.fill();}
    }
    const [mx,my]=marker ?? points.at(-1);
    ctx.beginPath();
    ctx.arc(fx(mx),fy(my),4,0,Math.PI*2);
    ctx.fillStyle="#fbf1c7";ctx.fill();
  }

  function planView(points,point) {
    const canvas=el("insolation");
    const ctx=canvas.getContext("2d");
    const {width:w,height:h}=canvas;
    const radius=Math.max(...points.map((p)=>p.distance_au));
    const scale=h*0.40/radius;
    const sx=(p)=>w*0.42+scale*p.x_au;
    const sy=(p)=>h/2-scale*p.y_au;
    ctx.clearRect(0,0,w,h);
    ctx.beginPath();
    points.forEach((p,i)=>i===0?ctx.moveTo(sx(p),sy(p)):ctx.lineTo(sx(p),sy(p)));
    ctx.strokeStyle="#637893";ctx.lineWidth=1.5;ctx.stroke();
    const star={x_au:0,y_au:0};
    ctx.beginPath();ctx.moveTo(sx(star),sy(star));ctx.lineTo(sx(point),sy(point));
    ctx.setLineDash([3,5]);ctx.stroke();ctx.setLineDash([]);
    for (const [body,color] of [[star,"#e8bf80"],[point,"#86dec2"]]) {
      ctx.beginPath();ctx.arc(sx(body),sy(body),4,0,Math.PI*2);ctx.fillStyle=color;ctx.fill();
    }
    ctx.font="13px system-ui";ctx.textAlign="left";ctx.fillStyle="#b9cadd";
    ctx.fillText("恒星在焦点",w*0.65,54);
    ctx.fillText("距离 "+format(point.distance_au,3)+" au",w*0.65,78);
    ctx.fillText("俯视双体轨道",w*0.65,102);
  }

  function drawLedger(ledger) {
    const mass=ledger.substrate+ledger.surface_and_life+ledger.in_transit+ledger.undiscovered;
    const netWork=ledger.received_work-ledger.dissipated_work;
    readings("world-ledger",[
      ["可用底物",format(ledger.substrate)],
      ["生命与设施",format(ledger.surface_and_life)],
      ["在途物料",format(ledger.in_transit)],
      ["未勘测物料",format(ledger.undiscovered)],
      ["物料合计",format(mass)+"／"+format(ledger.expected_material),mass===ledger.expected_material],
      ["物料差额",format(mass-ledger.expected_material),mass===ledger.expected_material],
      ["累计取能",format(ledger.received_work)],
      ["累计散热",format(ledger.dissipated_work)],
      ["存储可用功",format(ledger.stored_work)],
      ["可用功差额",format(netWork-ledger.stored_work),netWork===ledger.stored_work],
    ]);
  }

  async function series(data, site, name, request) {
    const tick=data.state.tick;
    const element=el("series-kind");
    const key=element.value;
    const [label,unit]=gameLabels[key];
    const p=data.state.planets[site];
    const current={cells:p.cells.length,organisms:p.surface?.bodies.length??0,stock:p.stock,work:p.charge};
    el("series-title").textContent=name+" · "+label;
    let points=[];
    let failed=false;
    if (!data.historical) {
      try {
        const response=await fetch("/api/evolution/series/"+site+"/"+tick);
        if (!response.ok) throw new Error("series unavailable");
        points=(await response.json()).points.map((sample)=>[sample.tick,sample.site[key]]);
      } catch { failed=true; }
    }
    if (request!==revision) return;
    if (points.at(-1)?.[0]!==tick) points.push([tick,current[key]]);
    graph(el("committed-series"),points,{color:"#86dec2",unit:"提交步",integer:true});
    const last="第 "+format(tick)+" 步 · "+format(current[key])+" "+unit;
    el("series-caption").textContent=data.historical ? "历史快照 · "+last
      : (failed?"无法读取本次运行采样 · ":points.length===1?"开始收集提交样本 · ":"本次运行每 4 步采样 · 虚线连接采样点 · ")+last;
  }

  async function select(data,site,name) {
    if (!data?.observatory) return;
    selectedData={data,site,name};
    const request=++revision;
    const {observatory:observed,ledger}=data;
    const reading=earthMode?observed.earth:observed.sites[site];
    const {orbit,point}=reading;
    const target=earthMode?"地球参照 · 名义参数":name+" · 生成参数";
    el("obs-context").textContent=target+" · 第 "+format(observed.tick)+" 步物理估算";
    el("observe-site").setAttribute("aria-pressed",String(!earthMode));
    el("observe-earth").setAttribute("aria-pressed",String(earthMode));
    if(earthMode && !earthRequested){earthRequested=true;earthImage.src="/earth-blue-marble.jpg";}
    drawGlobe(reading);
    drawLedger(ledger);
    readings("orbital-readings",[
      ["距恒星／半长轴",format(point.distance_au,3)+"／"+format(orbit.semi_major_au,3)+" au"],
      ["公转周期",format(reading.period_days,1)+" 日"],
      ["轨道偏心率",format(orbit.eccentricity,3)],
      ["入射辐照度",format(point.incident_w_m2)+" W/m²"],
      ["全球平均吸收",format(point.absorbed_w_m2,1)+" W/m²"],
      ["辐射平衡温度",format(point.equilibrium_k,1)+" K"],
      ["球面反照率",format(orbit.bond_albedo,3)],
      ["恒星质量／光度",format(orbit.stellar_mass_solar,2)+" M☉／"+format(orbit.stellar_luminosity_solar,2)+" L☉"],
      ["可见圆面被照亮",format(point.illuminated_fraction*100)+"%"],
    ]);
    void series(data,site,name,request);
    const identifier=earthMode?"earth":String(site);
    if (!curves.has(identifier)) {
      const pending=fetch("/api/evolution/orbit/"+identifier).then((response)=>{
        if (!response.ok) throw new Error("orbit unavailable");
        return response.json();
      }).catch((error)=>{curves.delete(identifier);throw error;});
      curves.set(identifier,pending);
    }
    try {
      const {points}=await curves.get(identifier);
      if (request!==revision) return;
      if (el("orbit-plot").value==="plane") {
        planView(points,point);
        el("insolation").ariaLabel="轨道平面和当前星体位置";
        el("insolation-caption").textContent="恒星和行星的图标直径放大显示";
      } else {
        const flux=points.map((o)=>o.incident_w_m2);
        graph(el("insolation"),points.map((o)=>[o.time_fraction*100,o.incident_w_m2]),{
          color:"#e8bf80",unit:"轨道时间进度 %",marker:[point.time_fraction*100,point.incident_w_m2],
        });
        el("insolation").ariaLabel="一圈轨道内的入射辐照度曲线";
        el("insolation-caption").textContent="入射辐照度范围 "+format(Math.min(...flux))+"–"+format(Math.max(...flux))+" W/m²";
      }
    } catch {
      if (request!==revision) return;
      graph(el("insolation"),[]);
      el("insolation-caption").textContent="暂时无法读取轨道曲线";
    }
  }

  function refresh() {
    if (selectedData) void select(selectedData.data,selectedData.site,selectedData.name);
  }
  earthImage.onload=()=>{
    const image=document.createElement("canvas");
    image.width=earthImage.naturalWidth;image.height=earthImage.naturalHeight;
    const context=image.getContext("2d");
    context.drawImage(earthImage,0,0);
    earthTexture=context.getImageData(0,0,image.width,image.height);
    if (earthMode) refresh();
  };
  earthImage.onerror=()=>{earthUnavailable=true;if(earthMode) refresh();};
  el("observe-site").onclick=()=>{earthMode=false;refresh();};
  el("observe-earth").onclick=()=>{earthMode=true;refresh();};
  el("series-kind").onchange=refresh;
  el("orbit-plot").onchange=refresh;
  return {select};
})();

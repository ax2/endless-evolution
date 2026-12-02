"use strict";

const $ = (id) => document.getElementById(id);
const nameOf = (site) => ["潮源", "近邻", "远星"][site] ?? "勘测地 " + (site + 1);
const scales = {cell: "细胞生态", organization: "协作组织", organism: "多细胞", settlement: "聚落", industry: "地表工业", space: "行星际", interstellar: "星际", intergalactic: "跨星系"};
const traits = {uptake: "摄取", adhesion: "黏附", signal: "信号"};
const seasons = {mild: "平稳", bloom: "丰光期", storm: "风暴期"};
const policies = {balance: "均衡运行", conserve: "保留底物", build: "优先建设"};
let view;
let liveView;
let frameRequest = 0;
let timelineContents = "";
let timelineRows = new Map();
let selected = 0;

function element(tag, content, className) {
  const node = document.createElement(tag);
  if (content !== undefined) node.textContent = content;
  if (className) node.className = className;
  return node;
}

const cards = [];
function addSite(planet, index) {
  const name = nameOf(index);
  $("site").add(new Option(name, index));
  const card = element("button", undefined, "planet");
  card.type = "button";
  const orb = element("span", undefined, "orb");
  orb.setAttribute("aria-hidden", "true");
  card.classList.add("planet-" + (index % 3));
  const count = element("span");
  const facility = element("span", undefined, "planet-meta");
  const system = (planet.galaxy === 0 ? "初星系" : "彼岸星系") + " · 恒星 " + (planet.star + 1);
  card.append(element("span", system, "eyebrow"), orb, element("span", name, "planet-name"), count, facility);
  card.onclick = () => select(index);
  $("map").append(card);
  cards.push({card, count, facility});
}

function select(index) {
  selected = index;
  $("site").value = index;
  if (view) {
    renderSites(view.state);
    renderTimeline(view);
    void observatory.select(view, selected, nameOf(selected));
  }
}

$("site").onchange = (event) => select(Number(event.target.value));
$("filter").onchange = () => { if (view) renderTimeline(view); };
$("genesis").onclick = () => openFrame(0, 0);
$("return-live").onclick = () => {
  frameRequest++;
  $("history-status").textContent = "";
  if (liveView) render(liveView);
};

function modelLabel(model) {
  switch (model.state) {
    case "disabled": return "模型已停用，按自然规则演化";
    case "unavailable": return "模型暂不可用，按自然规则演化";
    case "no_population": return "当前没有可研究的种群";
    case "awaiting_birth": return "候选已通过试验，等待携带该变体的子代出生";
    case "thinking": return model.model + " · 正在研究第 " + model.tick + " 步";
    case "submitted": return model.model + " · 已返回第 " + model.tick + " 步的候选";
    case "failed": return model.model + " · 上次请求未获得有效候选";
    default: return "正在查找本地模型";
  }
}

function renderSites(state) {
  selected = Math.min(selected, state.planets.length - 1);
  state.planets.forEach((planet, index) => {
    if (!cards[index]) addSite(planet, index);
    const {card, count, facility} = cards[index];
    card.setAttribute("aria-pressed", String(index === selected));
    count.textContent = planet.cells.length + " 个游离细胞 · " + (planet.surface?.bodies.length ?? 0) + " 个体";
    facility.textContent = "底物 " + planet.stock + " · " + (planet.organization?.facility ? "有发射设施" : "可用功 " + planet.charge);
  });
  cards.forEach(({card}, index) => {
    card.hidden = index >= state.planets.length;
    $("site").options[index].disabled = card.hidden;
    $("site").options[index].hidden = card.hidden;
  });
  $("site").value = selected;
  routeNetwork.render(state, selected, nameOf);
  const transit = [
    ...state.in_transit.map((ship) => [ship, "移民 #" + ship.cell.id]),
    ...(state.traffic ?? []).map((trip) => [trip, freightLabel(trip)]),
  ];
  $("flight").textContent = transit.map(([trip, name]) =>
    nameOf(trip.from) + " → " + nameOf(trip.to) + " · " + name + " · 剩余 " + (trip.arrives - state.tick) + " 步"
  ).join(" ｜ ") || "暂无在途航行或通信";
  const planet = state.planets[selected];
  renderSurface(planet);
  const out = $("lineages");
  if (!planet.cells.length) {
    out.replaceChildren(element("p", "尚无游离细胞。", "empty"));
    return;
  }
  const org = planet.organization;
  const summary = org ? "组织成员 " + org.members.length + " · 知识存档 " + org.archive : "尚未形成组织";
  const table = element("table");
  const head = table.createTHead().insertRow();
  for (const label of ["细胞", "亲本", "摄取", "黏附", "信号"]) head.append(element("th", label));
  const body = table.createTBody();
  for (const cell of planet.cells) {
    const row = body.insertRow();
    for (const value of ["#" + cell.id, cell.parent ? "#" + cell.parent : "创始", cell.genome.uptake, cell.genome.adhesion, cell.genome.signal]) {
      row.append(element("td", value));
    }
  }
  out.replaceChildren(element("p", summary, "empty"), table);
}

function metrics(rows) {
  const list = element("dl", undefined);
  for (const [label, value] of rows) {
    const row = element("div", undefined, "measure");
    row.append(element("dt", label), element("dd", value));
    list.append(row);
  }
  return list;
}

function renderSurface(planet) {
  const surface = planet.surface;
  $("surface-title").textContent = nameOf(selected) + " · 地表观测";
  $("environment").replaceChildren(metrics([
    ["环境", seasons[surface?.season] ?? "平稳"],
    ["可用底物", planet.stock],
    ["可用功", planet.charge],
    ["局部知识", planet.organization?.archive ?? 0],
  ]));
  const bodies = surface?.bodies ?? [];
  const organisms = $("organisms");
  if (!bodies.length) {
    organisms.replaceChildren(element("p", "当前地表尚无多细胞个体。", "empty"));
  } else {
    const table = element("table");
    const head = table.createTHead().insertRow();
    for (const label of ["个体", "亲体", "供给核心", "外壳", "年龄"]) head.append(element("th", label));
    const rows = table.createTBody();
    for (const body of bodies) {
      const row = rows.insertRow();
      for (const value of ["#" + body.id, body.parent ? "#" + body.parent : "聚合",
        body.core.reserve + " 储备", body.armor + " 护甲", body.age]) row.append(element("td", value));
    }
    organisms.replaceChildren(table, metrics([["已产生芽体", surface.buds]]));
  }
  const s = surface?.settlement;
  const settlement = $("settlement");
  if (!s) {
    settlement.replaceChildren(element("p", "聚落尚未建立。", "empty"));
    return;
  }
  const works = element("div", undefined, "works");
  for (const [name, built] of [["工坊", s.workshop], ["发射设施", planet.organization?.facility], ["中继站", s.relay]]) {
    works.append(element("span", name + (built ? "已建" : "待建"), built ? "ready" : undefined));
  }
  settlement.replaceChildren(metrics([
    ["生产决策", policies[s.policy]],
    ["仓储", s.ore + " 原料／" + s.parts + " 部件"],
    ["货场待转入", s.dock],
    ["远地蓝图", s.blueprint_from == null ? "待收" : nameOf(s.blueprint_from)],
    ["本地试制", s.blueprint_trials + "／2"],
    ["累积收到部件", s.delivered],
  ]), works);
  if (s.workshop && planet.maintenance) {
    const {wear, scrap} = planet.maintenance;
    const meter = element("meter");
    meter.min = 0;
    meter.max = 12;
    meter.high = 7;
    meter.optimum = 0;
    meter.value = wear;
    meter.setAttribute("aria-label", "设备磨损");
    const reading = element("div", undefined, "wear-reading");
    reading.append(element("span", "设备磨损 " + wear + "/12 · " + (wear >= 12 ? "停机，手工制件" : "可用")), meter,
      element("span", "待回收废料 " + scrap));
    settlement.append(reading);
  }
}

function freightLabel(transfer) {
  if (transfer.freight === "order_blueprint") return "蓝图请求";
  if (transfer.freight === "order_parts") return "部件请求";
  return transfer.freight === "blueprint" ? "工坊蓝图" : transfer.units + " 个部件";
}

function describe(effect) {
  const place = nameOf(effect.planet);
  switch (effect.kind) {
    case "maintenance_introduced": return "世界开始记录设备磨损、检修与回收";
    case "district_offline": return place + " · 设备停机，暂停勘测、发射和新调度，在途运输继续";
    case "equipment_serviced": return place + " · 用一份部件和 3 单位功检修，磨损降至 " + effect.wear;
    case "scrap_recycled": return place + " · 用 2 单位功将一份废料还原为底物";
    case "birth": return place + " · #" + effect.parent + " 复制为 #" + effect.id + (effect.model_assisted ? " · 继承模型候选变体" : "");
    case "death": return place + " · #" + effect.id + " 的体物质回到栖地";
    case "organized": return place + " · #" + effect.founders.join(" 与 #") + " 发起协作组织";
    case "season_changed": return place + " · 进入" + seasons[effect.season];
    case "body_formed": return place + " · #" + effect.cells.join(" 与 #") + " 分化为个体 #" + effect.id;
    case "body_budded": return place + " · 个体 #" + effect.parent + " 产生芽体 #" + effect.id;
    case "body_weathered": return place + " · #" + effect.id + " 在风暴中受损，护甲 " + effect.armor;
    case "body_repaired": return place + " · #" + effect.id + " 消耗供给修复外壳，护甲 " + effect.armor;
    case "body_died": return place + " · 个体 #" + effect.id + " 分解，物料回归底物";
    case "settlement_founded": return place + " · 个体 #" + effect.body + " 建立聚落";
    case "policy_changed": return place + " · 聚落改为" + policies[effect.policy];
    case "part_made": return place + " · 一份原料加工成部件，耗功 " + effect.work;
    case "workshop_built": return place + " · 聚落用自有部件建成工坊";
    case "relay_built": return place + " · 中继站开始运行";
    case "blueprint_trial": return place + " · " + (effect.pass === 2 ? "完成蓝图试制，部件加工耗功下降" : "完成首次蓝图试制");
    case "transfer_sent":
    case "transfer_arrived": {
      const trip = effect.transfer;
      return nameOf(trip.from) + " → " + nameOf(trip.to) + " · " + freightLabel(trip) +
        (effect.kind === "transfer_sent" ? "发出，预计第 " + trip.arrives + " 步抵达" : "已抵达");
    }
    case "facility": return place + " · 组织建造发射设施";
    case "survey": return nameOf(effect.from) + " · 勘测到" + nameOf(effect.to) + " · 航程 " + effect.distance + " 步";
    case "departure": return nameOf(effect.from) + " → " + nameOf(effect.to) + " · #" + effect.id + " 出发";
    case "arrival": return nameOf(effect.to) + " · 来自" + nameOf(effect.from) + "的 #" + effect.id + " 抵达";
    case "assessed":
      return place + " · " + effect.model + " 提议" + traits[effect.edit.trait] + (effect.edit.delta > 0 ? " +1" : " −1") +
        " · 对照 " + effect.control + " / 候选 " + effect.treatment + " · " + (effect.improves ? "允许进入一次复制" : "未通过");
    case "proposal_expired": return place + " · 模型候选已失效";
    default: return effect.kind;
  }
}

function renderTimeline(data) {
  const filter = $("filter").value;
  const events = filter === "milestones" ? data.milestones : data.timeline;
  const related = (effect) => [effect.planet, effect.from, effect.to, effect.transfer?.from, effect.transfer?.to];
  const rows = events.filter(({effect}) => {
    if (filter === "site") return related(effect).includes(selected);
    if (filter === "traffic") return ["transfer_sent", "transfer_arrived", "departure", "arrival"].includes(effect.kind);
    return true;
  });
  if (filter !== "milestones") rows.splice(50);
  const contents = JSON.stringify([filter,rows]);
  if (contents === timelineContents) return;
  timelineContents = contents;
  const timeline = $("timeline");
  const nextRows = new Map();
  for (const {tick,effect} of rows) {
    const key = JSON.stringify([filter,tick,effect]);
    const previous = timelineRows.get(key);
    if (previous) {
      nextRows.set(key,previous);
      continue;
    }
    const node = element("li");
    const destination = effect.planet ?? effect.to ?? effect.transfer?.to;
    const message = element(destination === undefined ? "span" : "button", describe(effect));
    if (destination !== undefined) {
      message.type = "button";
      message.onclick = () => select(destination);
    }
    const time = element(filter === "milestones" ? "button" : "time", "第 " + tick + " 步", filter === "milestones" ? "frame-link" : undefined);
    if (filter === "milestones") {
      time.type = "button";
      time.onclick = () => openFrame(tick, destination ?? selected);
    }
    node.append(time, message);
    nextRows.set(key,node);
  }
  if (!rows.length) nextRows.set("empty",element("li", "近期暂无此类事件。", "empty"));
  for (const [key,node] of timelineRows) {
    if (!nextRows.has(key) || nextRows.get(key)!==node) node.remove();
  }
  // Keep existing event controls mounted as new commitments arrive.
  let cursor = timeline.firstChild;
  for (const node of nextRows.values()) {
    if (node===cursor) cursor=cursor.nextSibling;
    else timeline.insertBefore(node,cursor);
  }
  timelineRows=nextRows;
}

function render(data, force = false) {
  if (view?.hash !== data.hash || force) {
    const {state, scale, hash} = data;
    $("scale").textContent = scales[scale];
    $("scales").replaceChildren(...Object.entries(scales).map(([key, label]) => {
      const item = element("li", label);
      if (key === scale) item.setAttribute("aria-current", "step");
      return item;
    }));
    const population = state.planets.reduce((n, p) => n + p.cells.length + 2 * (p.surface?.bodies.length ?? 0), state.in_transit.length);
    const settlements = state.planets.filter((p) => p.surface?.settlement).length;
    $("totals").textContent = state.planets.length + " 处天体 · " + population + " 个活细胞 · " + settlements + " 座聚落";
    $("audit").textContent = "已提交 " + hash.slice(0, 12);
    renderSites(state);
    renderTimeline(data);
    void observatory.select(data, selected, nameOf(selected));
  }
  $("return-live").hidden = !data.historical;
  $("clock").textContent = (data.historical ? "历史快照 · " : data.paused ? "已暂停 · " : "自动演化 · ") + "第 " + data.state.tick + " 步";
  $("model").textContent = data.historical ? "正在查看历史，实时世界仍在推进。" : modelLabel(data.model);
  view = data;
}

async function openFrame(tick, site) {
  const request = ++frameRequest;
  $("history-status").textContent = "读取快照中";
  try {
    const response = await fetch("/api/evolution/frame/" + tick);
    if (!response.ok) throw new Error("快照暂不可用");
    const snapshot = await response.json();
    if (request !== frameRequest) return;
    selected = site;
    render(snapshot, true);
    $("history-status").textContent = "";
  } catch {
    if (request === frameRequest) $("history-status").textContent = "无法读取快照";
  }
}

async function poll() {
  try {
    const response = await fetch("/api/evolution");
    if (!response.ok) throw new Error("世界暂时不可用");
    liveView = await response.json();
    if (!view?.historical) render(liveView);
  } catch {
    if (!view?.historical) $("clock").textContent = "与世界断开，正在重试";
  } finally {
    setTimeout(poll, 1000);
  }
}

poll();

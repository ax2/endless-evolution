"use strict";

const $ = (id) => document.getElementById(id);
const nameOf = (site) => ["潮源", "近邻", "远星"][site] ?? "勘测地 " + (site + 1);
const scales = {cell: "细胞生态", organization: "协作组织", industry: "地表工业", space: "行星际", interstellar: "星际", intergalactic: "跨星系"};
const traits = {uptake: "摄取", adhesion: "黏附", signal: "信号"};
let view;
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
  if (view) renderSites(view.state);
}

$("site").onchange = (event) => select(Number(event.target.value));
$("filter").onchange = () => { if (view) renderTimeline(view.timeline); };

function modelLabel(model) {
  switch (model.state) {
    case "disabled": return "模型已停用，按自然规则演化";
    case "unavailable": return "未发现本地模型，按自然规则演化";
    case "no_population": return "当前没有可研究的种群";
    case "awaiting_birth": return "候选已通过试验，等待携带该变体的子代出生";
    case "thinking": return model.model + " · 正在研究第 " + model.tick + " 步";
    case "submitted": return model.model + " · 已返回第 " + model.tick + " 步的候选";
    case "failed": return model.model + " · 上次请求未获得有效候选";
    default: return "正在查找本地模型";
  }
}

function renderSites(state) {
  state.planets.forEach((planet, index) => {
    if (!cards[index]) addSite(planet, index);
    const {card, count, facility} = cards[index];
    card.setAttribute("aria-pressed", String(index === selected));
    count.textContent = planet.cells.length + " 个细胞";
    facility.textContent = "底物 " + planet.stock + " · " + (planet.organization?.facility ? "有发射设施" : "可用功 " + planet.charge);
  });
  $("flight").textContent = state.in_transit.length
    ? state.in_transit.map((ship) => nameOf(ship.from) + " → " + nameOf(ship.to) + " · 携带细胞 #" + ship.cell.id + " · 剩余 " + (ship.arrives - state.tick) + " 步").join(" ｜ ")
    : "当前无在途航行";
  const planet = state.planets[selected];
  const out = $("lineages");
  if (!planet.cells.length) {
    out.replaceChildren(element("p", "尚无活细胞。", "empty"));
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

function describe(effect) {
  const place = nameOf(effect.planet);
  switch (effect.kind) {
    case "birth": return place + " · #" + effect.parent + " 复制为 #" + effect.id + (effect.model_assisted ? " · 继承模型候选变体" : "");
    case "death": return place + " · #" + effect.id + " 的体物质回到栖地";
    case "organized": return place + " · #" + effect.founders.join(" 与 #") + " 发起协作组织";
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

function renderTimeline(timeline) {
  const all = $("filter").value === "all";
  const rows = timeline.filter(({effect}) => all || effect.model_assisted || !["birth", "death"].includes(effect.kind)).slice(0, 30);
  $("timeline").replaceChildren(...rows.map(({tick, effect}) => {
    const node = element("li");
    node.append(element("time", "第 " + tick + " 步"), element("span", describe(effect)));
    return node;
  }));
  if (!rows.length) $("timeline").append(element("li", "近期暂无此类事件。", "empty"));
}

function render(data) {
  if (view?.hash !== data.hash) {
    const {state, scale, timeline, hash} = data;
    $("scale").textContent = scales[scale];
    $("scales").replaceChildren(...Object.entries(scales).map(([key, label]) => {
      const item = element("li", label);
      if (key === scale) item.setAttribute("aria-current", "step");
      return item;
    }));
    const population = state.planets.reduce((n, p) => n + p.cells.length, state.in_transit.length);
    $("totals").textContent = population + " 个活细胞 · 累计取能 " + state.input + " · 累计散热 " + state.heat;
    $("audit").textContent = "已提交 " + hash.slice(0, 12);
    renderSites(state);
    renderTimeline(timeline);
  }
  $("clock").textContent = (data.paused ? "已暂停 · " : "自动演化 · ") + "第 " + data.state.tick + " 步";
  $("model").textContent = modelLabel(data.model);
  view = data;
}

async function poll() {
  try {
    const response = await fetch("/api/evolution");
    if (!response.ok) throw new Error("世界暂时不可用");
    render(await response.json());
  } catch {
    $("clock").textContent = "与世界断开，正在重试";
  } finally {
    setTimeout(poll, 1000);
  }
}

poll();

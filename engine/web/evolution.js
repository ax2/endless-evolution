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
const reliefDecisions = {approve: "批准发货", protect_reserve: "本地库存不足", protect_workshop: "本地设备需要检修",
  storm: "风暴期间暂停发货", insufficient_work: "可用功不足"};
const recoveryStages = {sorting: "分拣", remanufacturing: "再制", inspection: "检验"};
const recoverySources = {launchpad: "拆解发射台", worn_parts: "再制磨损废件"};
const freightPhases = {request: "寻源信号", cargo: "原料", refusal: "拒绝回执", return: "退运原料"};
const holdReasons = {warehouse_full: "仓库空间不足", station_offline: "设备停机", storm: "风暴",
  insufficient_work: "可用功不足", departure_occupied: "发货时隙已占用", delivery_expired: "超过交付期限"};
const supplyModes = {routine: "常规生产", reserve: "缺料 · 检修优先", reroute: "退运 · 改选供方"};
const techniques = {precision: "精密加工", durability: "耐久检修"};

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
$("relief-history").onclick = () => {
  $("filter").value = "relief";
  if (view) renderTimeline(view);
  $("filter").focus();
};
$("recovery-history").onclick = () => {
  $("filter").value = "recovery";
  if (view) renderTimeline(view);
  $("filter").focus();
};
$("freight-history").onclick = () => {
  $("filter").value = "logistics";
  if (view) renderTimeline(view);
  $("filter").focus();
};
$("supply-history").onclick = () => {
  $("filter").value = "supply";
  if (view) renderTimeline(view);
  $("filter").focus();
};
$("industry-history").onclick = () => {
  $("filter").value = "industry";
  if (view) renderTimeline(view);
  $("filter").focus();
};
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
  renderRelief(state);
  renderRecovery(state);
  const transit = [
    ...state.in_transit.map((ship) => [ship, "移民 #" + ship.cell.id]),
    ...(state.traffic ?? []).map((trip) => [trip, freightLabel(trip)]),
  ];
  $("flight").textContent = transit.map(([trip, name]) =>
    nameOf(trip.from) + " → " + nameOf(trip.to) + " · " + name + " · 剩余 " + (trip.arrives - state.tick) + " 步"
  ).join(" ｜ ") || "暂无在途航行或通信";
  const planet = state.planets[selected];
  const supplyMode = state.logistics?.supply_enabled && planet.surface?.settlement?.relay
    ? state.logistics.stations[selected].supply?.mode ?? "routine" : undefined;
  renderSurface(planet, supplyMode);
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

function renderFreight(state, totals) {
  const returns = !!state.logistics?.returns_enabled;
  $("freight-section").hidden = !totals;
  $("ore-legend").hidden = !totals;
  $("ore-return-legend").hidden = !returns;
  $("ore-return-rules").hidden = !returns;
  $("ore-return-total").hidden = !returns;
  $("filter").querySelector('[value="logistics"]').hidden = !totals;
  if (!totals) {
    if ($("filter").value === "logistics") $("filter").value = "milestones";
    return;
  }
  $("ore-travelling").textContent = totals.travelling;
  $("ore-held").textContent = totals.held;
  $("ore-received").textContent = totals.received;
  $("ore-returned").textContent = totals.returned;
  $("ore-cross-galaxy").textContent = totals.cross_galaxy;
  const shipments = state.logistics.shipments;
  $("freight-empty").hidden = !!shipments.length;
  const rows = shipments.map((job) => {
    const row = element("tr");
    const route = element("td", "原料 #" + job.id);
    route.append(element("small", job.route.map(nameOf).join(" → ")));
    const leg = routeNetwork.freightLeg(job);
    const here = job.route[job.cursor];
    const station = state.planets[here];
    let waiting = freightPhases[job.phase] + "待发";
    if (job.phase === "request" && job.cursor === job.route.length - 1) waiting = "等待供应站备料";
    if (job.phase === "cargo") {
      if (job.cursor === 0) waiting = station.surface.settlement.ore > 2 ? "仓库空间不足，终点暂存" : "已到站，等待入库";
      else if (station.maintenance.wear >= 12) waiting = "设备停机，暂存";
      else if (station.surface.season === "storm") waiting = "风暴期间暂存";
      else waiting = "暂存，等待下一航段";
    }
    if (job.phase === "return") {
      if (job.cursor === job.route.length - 1) waiting = "等候供应站收回底物";
      else if (station.surface.season === "storm") waiting = "风暴期间暂存退运原料";
      else if (station.maintenance.wear >= 12) waiting = "等待应急发货";
      else waiting = "等待下一退运航段";
    }
    const position = leg
      ? nameOf(leg.from) + " → " + nameOf(leg.to) + " · " + freightPhases[job.phase] + " · 第 " + leg.arrives + " 步到达" +
        (leg.emergency ? " · 应急发货" : "")
      : nameOf(here) + " · " + waiting;
    const custody = element("td", position);
    if (job.phase === "cargo" && job.delivery_due != null)
      custody.append(element("small", "交付期限 · 第 " + job.delivery_due + " 步"));
    row.append(route, custody, element("td", ["cargo", "return"].includes(job.phase) ? nameOf(job.route[0]) : "尚无货物"));
    return row;
  });
  $("freight-shipments").replaceChildren(...rows);
}

function renderSupply(state) {
  const network = state.logistics;
  $("supply-section").hidden = !network?.supply_enabled;
  $("filter").querySelector('[value="supply"]').hidden = !network?.supply_enabled;
  if (!network?.supply_enabled) {
    if ($("filter").value === "supply") $("filter").value = "milestones";
    return;
  }
  const byGalaxy = [0, 0];
  const rows = [];
  for (const [site, station] of network.stations.entries()) {
    const plan = station.supply;
    const notice = station.return_notice;
    const mode = plan?.mode ?? "routine";
    if (mode === "routine" && !notice) continue;
    const planet = state.planets[site];
    const shop = planet.surface.settlement;
    byGalaxy[planet.galaxy]++;
    const row = element("tr");
    const location = element("td", nameOf(site));
    location.append(element("small", planet.galaxy ? "彼岸星系" : "初星系"));
    const production = element("td", supplyModes[mode]);
    production.dataset.mode = mode;
    if (mode !== "routine") {
      production.append(element("small", "第 " + plan.since + " 步起 · 日常扩建与试制暂缓"));
      if (plan.stable_steps) production.append(element("small", "库存已稳定 " + plan.stable_steps + "／12 步"));
    }
    const inventory = element("td", shop.ore + " 原料 · " + (shop.parts + shop.dock) + " 部件");
    inventory.append(element("small", planet.stock + " 底物"));
    const job = network.shipments.find((shipment) => shipment.route[0] === site);
    let status = "等待下次原料申请条件";
    if (notice) status = "运单 #" + notice.shipment + (notice.arrives == null
      ? " · 供方待发退运确认" : " · 确认将在第 " + notice.arrives + " 步送达");
    else if (job) status = "运单 #" + job.id + " · " + nameOf(job.route.at(-1)) + " · " + freightPhases[job.phase];
    else if (station.retry_at > state.tick) status = "第 " + station.retry_at + " 步起可再申请";
    const supply = element("td", status);
    if (plan?.report) supply.append(element("small", "优先避开 " + nameOf(plan.report.supplier) + " · 运单 #" + plan.report.shipment));
    if (shop.requesting_parts) {
      const parts = state.traffic.find((transfer) => transfer.to === site && transfer.freight === "parts");
      supply.append(element("small", parts ? "备件在途 · 第 " + parts.arrives + " 步抵达" : "已发备件申请"));
    }
    row.append(location, production, inventory, supply);
    rows.push(row);
  }
  $("supply-summary").textContent = "初星系 " + byGalaxy[0] + " 座 · 彼岸星系 " + byGalaxy[1] + " 座调整中或等待确认";
  $("supply-empty").hidden = rows.length > 0;
  $("supply-sites").replaceChildren(...rows);
}

function renderIndustry(state) {
  const signals = state.design_signals;
  $("industry-section").hidden = !signals;
  $("design-legend").hidden = !signals;
  $("filter").querySelector('[value="industry"]').hidden = !signals;
  if (!signals) {
    if ($("filter").value === "industry") $("filter").value = "milestones";
    return;
  }
  let trials = 0;
  let adopted = 0;
  const rows = [];
  for (const [site, planet] of state.planets.entries()) {
    const lab = planet.lab;
    if (!lab) continue;
    const {active, trial, notes} = lab;
    if (!active && !trial && notes.every((source) => source == null)) continue;
    if (active) adopted++;
    if (trial) trials++;
    const location = element("td", nameOf(site));
    location.append(element("small", planet.galaxy ? "彼岸星系" : "初星系"));
    const practice = element("td", techniques[active] ?? "常规工艺");
    if (active) practice.append(element("small", "第 " + lab.adopted + " 步启用"));
    const research = element("td", trial ? techniques[trial.technique] + " · 已完成 " +
      trial.completed + "／" + trial.required + " 次对照试验" : "观察生产与检修");
    if (trial) research.append(element("small", trial.source == null ? "本地试验 · 占用 1 份样件" :
      "复验来自" + nameOf(trial.source) + "的工艺 · 占用 1 份样件"));
    for (const [index, technique] of Object.keys(techniques).entries()) {
      if (notes[index] != null) research.append(element("small", techniques[technique] + "记录来自" + nameOf(notes[index])));
    }
    const row = element("tr");
    row.append(location, practice, research);
    rows.push(row);
  }
  $("industry-summary").textContent = adopted + " 座聚落采用新工艺 · " + trials + " 项在研 · " + signals.length + " 条在途工艺记录";
  $("industry-empty").hidden = rows.length > 0;
  $("industry-sites").replaceChildren(...rows);
  $("design-signals").replaceChildren(...signals.map(({from,to,technique,arrives}) =>
    element("li", nameOf(from) + " → " + nameOf(to) + " · " + techniques[technique] + " · 第 " + arrives + " 步抵达")));
}

function renderRecovery(state) {
  const enabled = !!state.planets[0].recovery;
  $("recovery-section").hidden = !enabled;
  $("filter").querySelector('[value="recovery"]').hidden = !enabled;
  if (!enabled) {
    if ($("filter").value === "recovery") $("filter").value = "milestones";
    return;
  }
  const planet = state.planets[selected];
  const {batch, outage, produced} = planet.recovery;
  const work = Object.keys(recoveryStages);
  const current = batch ? work.indexOf(batch.stage) + 1 : -1;
  $("recovery-site").textContent = nameOf(selected) + " · 工坊";
  $("recovery-status").textContent = batch
    ? "第 " + batch.started + " 步预留 · " + recoverySources[batch.source] + " · "
       + (planet.surface?.season === "storm" ? "风暴期间暂停" : "待" + recoveryStages[batch.stage])
    : !planet.surface?.settlement?.workshop ? "工坊建成后可组织复产"
    : (outage ? "缺料停机 " + (outage === 18 ? "至少 18" : outage) + " 步" : "暂无在制批次")
      + " · 已检验 " + produced + " 份部件";
  Array.from($("recovery-stages").children).forEach((node,index) => {
    if (index === current) node.setAttribute("aria-current","step");
    else node.removeAttribute("aria-current");
    node.classList.toggle("done", index < current);
  });
  const sites = state.planets;
  const offline = sites.filter((p) => p.surface?.settlement?.workshop && p.maintenance?.wear >= 12).length;
  $("recovery-summary").textContent = offline + " 座工坊停机";
  $("recovery-active").textContent = sites.filter((p) => p.recovery.batch).length;
  $("recovery-parts").textContent = sites.reduce((n,p) => n + p.recovery.produced, 0);
  $("recovery-pads").textContent = sites.reduce((n,p) => n + p.recovery.dismantled, 0);
}

function renderRelief(state) {
  const councils = state.planets.flatMap((p) => p.council && p.surface?.settlement?.relay ? [p.council] : []);
  $("relief-section").hidden = !state.planets[0].council;
  $("relief-legend").hidden = $("relief-section").hidden;
  $("filter").querySelector('[value="relief"]').hidden = $("relief-section").hidden;
  if ($("relief-section").hidden) {
    if ($("filter").value === "relief") $("filter").value = "milestones";
    return;
  }
  const reduce = (measure) => councils.reduce((total,council) => total + measure(council), 0);
  $("relief-summary").textContent = councils.length + " 座中继站 · " + reduce((c) => Number(!!c.pending)) + " 项未结申请";
  $("relief-carried").textContent = (state.traffic ?? []).reduce((n,t) => n + (t.freight === "relief_parts" ? t.units : 0),0);
  $("relief-stored").textContent = reduce((c) => c.reserve?.units ?? 0);
  $("relief-used").textContent = reduce((c) => c.spent);
  const planet = state.planets[selected];
  const c = planet.council;
  $("relief-site").textContent = nameOf(selected) + " · 互助档案";
  if (!planet.surface?.settlement?.relay) {
    $("relief-status").textContent = "中继站建成后可参与互助。";
    $("relief-readings").replaceChildren();
    return;
  }
  const pending = c.pending;
  $("relief-status").textContent = pending
    ? "第 " + pending.petition.issued + " 步向" + nameOf(pending.petition.donor) + "申请 · "
      + (pending.approved ? "已收到批准，等待部件" : "等待答复")
    : c.reserve ? "来自" + nameOf(c.reserve.petition.donor) + "的部件已入应急储备"
    : state.tick < c.next_appeal ? "第 " + c.next_appeal + " 步后可再次求助" : "暂无未结申请";
  $("relief-readings").replaceChildren(...[
    ["连续缺件", c.shortage === 6 ? "至少 6 步" : c.shortage + " 步"], ["待审来函", c.inbox.length],
    ["累计发出", c.sent + " 部件"], ["累计收到", c.received + " 部件"],
    ["已用于检修", c.spent + " 部件"], ["本地拒绝", c.declined + " 次"],
  ].map(([label,value]) => {
    const row = element("div");
    row.append(element("dt",label), element("dd",value));
    return row;
  }));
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

function renderSurface(planet, supplyMode) {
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
    ...(supplyMode ? [["补给计划", supplyModes[supplyMode]]] : []),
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
  if (transfer.freight === "relief_petition") return "维修补给申请";
  if (transfer.freight === "relief_approved") return "批准回执";
  if (transfer.freight === "relief_rejected") return "拒绝回执";
  if (transfer.freight === "relief_parts") return "互助补给 · " + transfer.units + " 部件";
  if (transfer.freight === "order_blueprint") return "蓝图请求";
  if (transfer.freight === "order_parts") return "部件请求";
  return transfer.freight === "blueprint" ? "工坊蓝图" : transfer.units + " 个部件";
}

function describe(effect) {
  const place = nameOf(effect.planet);
  switch (effect.kind) {
    case "industry_learning_introduced": return "聚落开始根据本地生产与检修记录开展工艺试验";
    case "industry_trial_started": return place + " · " + (effect.source == null ? "启动试验" : "复验来自" + nameOf(effect.source) + "的记录")
      + " · " + techniques[effect.technique] + " · 近期生产 " + effect.parts + " 份部件、检修 " + effect.servicing + " 次";
    case "industry_benchmark": {
      const r = effect.result;
      const unit = effect.technique === "precision" ? " 份部件" : " 点磨损恢复";
      return place + " · " + techniques[effect.technique] + " · 第 " + effect.pass + " 次对照 · 常规 " +
        r.baseline_work + " 功／" + r.baseline_yield + unit + " · 候选 " + r.candidate_work + " 功／" + r.candidate_yield + unit;
    }
    case "industry_adopted": return place + " · 投入使用" + techniques[effect.technique]
      + (effect.source == null ? "" : " · 已复验" + nameOf(effect.source) + "的记录");
    case "industry_trial_stopped": return place + " · " + techniques[effect.technique] + "试验超时，样件转为废料";
    case "industry_design_sent": return nameOf(effect.signal.from) + " → " + nameOf(effect.signal.to) + " · 发出"
      + techniques[effect.signal.technique] + "记录 · 耗功 " + effect.work + " · 第 " + effect.signal.arrives + " 步抵达";
    case "industry_design_received": return nameOf(effect.signal.to) + " · 收到" + nameOf(effect.signal.from)
      + "的" + techniques[effect.signal.technique] + "记录";
    case "supply_planning_introduced": return "聚落启用库存监测与补给调整";
    case "supply_plan_changed": return place + " · " + supplyModes[effect.mode]
      + " · " + effect.ore + " 原料／" + effect.service_parts + " 部件／" + effect.substrate + " 底物"
      + (effect.report ? " · 收到运单 #" + effect.report.shipment + " 的退运确认" : "");
    case "supply_ore_extracted": return place + " · 耗功 " + effect.work + "，应急提炼 1 份原料，余 " + effect.substrate_after + " 底物";
    case "supply_route_changed": return place + " · 运单 #" + effect.shipment + " 优先避开" + nameOf(effect.avoided_supplier)
      + " · " + effect.route.map(nameOf).join(" → ");
    case "supply_return_reported": return nameOf(effect.supplier) + " · 耗功 " + effect.work + "发出运单 #" + effect.shipment
      + " 的退运确认 · 第 " + effect.arrives + " 步抵达" + nameOf(effect.buyer);
    case "logistics_introduced": return "启用多航段原料转运";
    case "freight_returns_introduced": return "启用原料交付期限与退运制度";
    case "ore_requested": return "原料 #" + effect.shipment + " · 申请路线 " + effect.route.map(nameOf).join(" → ");
    case "logistics_departed": return "原料 #" + effect.shipment + " · " + freightPhases[effect.phase] + "从"
      + nameOf(effect.from) + "发往" + nameOf(effect.to) + " · 耗功 " + effect.work + " · 第 " + effect.arrives + " 步到达"
      + (effect.emergency ? " · 应急发货" : "");
    case "logistics_arrived": return "原料 #" + effect.shipment + " · " + freightPhases[effect.phase] + "到达" + nameOf(effect.to);
    case "ore_packed": return "原料 #" + effect.shipment + " · " + nameOf(effect.supplier) + "备料 " + effect.units
      + " 份，耗功 " + effect.work + " · 货主 " + nameOf(effect.buyer)
      + (effect.delivery_due != null ? " · 第 " + effect.delivery_due + " 步前交付（含当步）" : "");
    case "ore_unavailable": return "原料 #" + effect.shipment + " · " + nameOf(effect.supplier) + "未能备料，发回拒绝";
    case "ore_request_closed": return "原料 #" + effect.shipment + " · " + nameOf(effect.buyer) + "收到拒绝，运单关闭";
    case "ore_delivered": return "原料 #" + effect.shipment + " · " + nameOf(effect.buyer) + "入库 " + effect.units
      + " 份 · " + effect.hops + " 段" + (effect.cross_galaxy ? " · 跨星系" : "");
    case "ore_return_started": return "原料 #" + effect.shipment + " · " + nameOf(effect.at) + "启动退运 · "
      + holdReasons[effect.reason] + " · 本站暂存 " + effect.waited + " 步";
    case "ore_returned": return "原料 #" + effect.shipment + " · " + nameOf(effect.supplier) + "收回 " + effect.units + " 份底物，运单关闭";
    case "recovery_introduced": return "工坊开始预留废件，并登记分阶段复产";
    case "recovery_started": return place + " · " + recoverySources[effect.source] + " · 预留 " + effect.material + " 份材料，耗功 " + effect.work;
    case "recovery_progress": return place + " · " + recoverySources[effect.source] + " · 完成"
      + (effect.stage === "inspection" ? "再制" : "分拣") + "，耗功 " + effect.work + "，下一步" + recoveryStages[effect.stage];
    case "recovery_completed": return place + " · 通过检验 · " + effect.parts + " 份部件入库、" + effect.residue + " 份底物回收，检验耗功 " + effect.work;
    case "launchpad_rebuilt": return place + " · 重建发射台，保留两份维修部件";
    case "relief_introduced": return "启用聚落互助协定，建立应急信号链";
    case "relief_decided": return place + " · 审理" + nameOf(effect.petition.requester) + "第 " + effect.petition.issued +
      " 步申请 · " + reliefDecisions[effect.decision] + " · 本地库存 " + effect.available_parts + " 部件，磨损 " + effect.wear + "/12";
    case "relief_used": return place + " · 使用来自" + nameOf(effect.petition.donor) + "的互助部件，磨损降至 " + effect.wear;
    case "maintenance_introduced": return "世界开始记录设备磨损、检修与回收";
    case "district_offline": return place + " · 设备停机，暂停勘测、发射及常规新调度，在途运输继续";
    case "equipment_serviced": return place + " · 用一份部件和 " +
      (effect.technique ? "4 单位功执行耐久检修" : "3 单位功检修") + "，磨损降至 " + effect.wear;
    case "part_made": return place + " · " + (effect.technique ? "精密加工" : "加工") + "一份部件，耗功 " + effect.work;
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
  const related = (effect) => [effect.planet, effect.from, effect.to, effect.transfer?.from, effect.transfer?.to,
    effect.signal?.from, effect.signal?.to, effect.petition?.requester, effect.petition?.donor,
    effect.buyer, effect.supplier, ...(effect.route ?? [])];
  const rows = events.filter(({effect}) => {
    if (filter === "site") return related(effect).includes(selected);
    if (filter === "traffic") return effect.shipment !== undefined || !!effect.signal ||
      ["transfer_sent", "transfer_arrived", "departure", "arrival"].includes(effect.kind);
    if (filter === "logistics") return effect.kind === "logistics_introduced" ||
      effect.kind === "freight_returns_introduced" || effect.shipment !== undefined;
    if (filter === "supply") return effect.kind.startsWith("supply_");
    if (filter === "industry") return effect.kind.startsWith("industry_") || !!effect.technique;
    if (filter === "relief") return effect.kind.startsWith("relief_") || !!effect.transfer?.petition;
    if (filter === "recovery") return effect.kind.startsWith("recovery_") || effect.kind === "launchpad_rebuilt";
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
    const destination = effect.planet ?? effect.to ?? effect.signal?.to ?? effect.transfer?.to ?? effect.buyer ?? effect.route?.[0];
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
    renderFreight(state, data.freight);
    renderSupply(state);
    renderIndustry(state);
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

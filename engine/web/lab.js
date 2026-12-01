"use strict";

const get = id => document.getElementById(id);
const lanes = ["a", "b"];
const actions = { observe: "继续发育", shelter: "迁往背潮湾", repair: "修复外壳", release: "释放芽体" };
const sites = { shelf: "潮线浅滩", cove: "背潮湾" };
const errors = {
  E_STALE_CHECKPOINT: "主线起点已更新，请重新选择历史回合。",
  E_STALE_TURN: "分支已有新进度。已重新读取，请确认下一步。",
  E_UNKNOWN_BRANCH: "该分支存档已不存在。",
  E_INVALID_BRANCH_ORIGIN: "分支的历史起点校验失败。"
};

let index, busy = false, comparisonTurn = null;
let reports = { a: null, b: null };

function element(tag, value) {
  const node = document.createElement(tag);
  if (value !== undefined) node.textContent = value;
  return node;
}

function option(value, label) {
  const node = element("option", label);
  node.value = value;
  return node;
}

function configure(select, options, value) {
  select.replaceChildren(...options.map(([key, label]) => option(key, label)));
  if (options.some(([key]) => String(key) === String(value))) select.value = value;
}

async function api(route, data) {
  const opts = data === undefined ? {} : {
    method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(data)
  };
  const response = await fetch("/api/lab" + route, opts);
  const answer = await response.json();
  if (!response.ok) throw new Error(answer.error);
  return answer;
}

function alertError(error) {
  get("error").hidden = !error;
  get("error").textContent = error ? (errors[error.message] || error.message) : "";
}

function showCheckpoint() {
  const point = index?.points.find(item => item.state.turn === Number(get("checkpoint").value));
  get("source-note").textContent = index?.source_run
    ? "《潮线之躯》主线存档 " + index.source_run + "。开分支会保留主线和原有历史。"
    : "先进入《潮线之躯》开始一局，建议推进到第 2 回合。";
  get("source-point").textContent = point ? "第 " + point.state.turn + " 回合结束 · 外壳 " +
    point.state.bodies[0].shell + "/2 · 起点 " + point.hash.slice(0, 12) : "";
  get("fork").disabled = busy || !point || point.state.turn >= 6;
  get("checkpoint").disabled = busy || !index?.points.length;
}

function matching(a, b) {
  return a && b && a.source_run === b.source_run && a.turn === b.turn && a.hash === b.hash;
}

function branchLabel(meta) {
  return "实验 " + meta.id + " · 主线 " + meta.origin.source_run + " / 回合 " + meta.origin.turn;
}

function pointAt(report, turn) {
  return report?.points.find(p => p.state.turn === turn);
}

async function refreshIndex(turn) {
  index = await api("");
  const viable = index.points.filter(p => p.state.turn < 6);
  configure(get("checkpoint"), viable.map(p => [p.state.turn, "第 " + p.state.turn + " 回合"]),
    turn ?? Math.min(2, viable.at(-1)?.state.turn ?? 0));
}

function saveSelection() {
  try { localStorage.setItem("ee.lab.selection", JSON.stringify(lanes.map(lane => reports[lane]?.id || 0))); }
  catch { /* The chapter remains usable without local storage. */ }
}

function renderBranches() {
  const choices = [["", "选择实验存档"], ...(index?.branches || []).map(meta => [meta.id, branchLabel(meta)])];
  for (const lane of lanes) {
    const report = reports[lane];
    configure(get("select-" + lane), choices, report?.id || "");
    get("select-" + lane).disabled = busy;
    const head = report?.points.at(-1);
    get("status-" + lane).textContent = head ? "第 " + head.state.turn + " 回合 · " +
      { running: "推进中", won: "已达目标", lost: "未达目标" }[report.outcome] : "待选择";
    get("origin-" + lane).textContent = report ? "起点 " + report.origin.hash.slice(0, 12) : "从同一历史回合开两条分支，可对照实验。";
    const actionSelect = get("action-" + lane);
    const options = report?.available.map(action => [action, actions[action]]);
    configure(actionSelect, options?.length ? options : [["", report ? "本分支已结算" : "先选择实验存档"]], actionSelect.value);
    actionSelect.disabled = busy || !report?.available.length;
    get("go-" + lane).disabled = actionSelect.disabled;
  }
  renderComparison();
  renderInspector();
}

function metricValue(value, turn, lane, kind, origin) {
  if (value === null) return element("span", "尚未达成");
  if (turn === null || turn < origin) return element("span", value);
  const button = element("button", value);
  button.type = "button";
  button.className = "metric-link";
  button.dataset.lane = lane;
  button.setAttribute("aria-label", "查看分支 " + lane.toUpperCase() + " 第 " + turn + " 回合" + kind + "证据");
  button.addEventListener("click", () => {
    get("inspect-lane").value = lane;
    get("scale").value = kind === "耗功" ? "site" : (kind === "子代发育" ? "body" : "tissue");
    renderInspector(turn);
    get("evidence-section").scrollIntoView({ block: "start" });
    get("inspect-turn").focus({ preventScroll: true });
  });
  return button;
}

function renderComparison() {
  const { a, b } = reports;
  const menu = get("compare-turn");
  const target = get("comparison");
  const note = get("comparison-note");
  target.replaceChildren();
  if (!a || !b || a.id === b.id || !matching(a.origin, b.origin)) {
    configure(menu, [], "");
    menu.disabled = true;
    note.textContent = !a || !b ? "选择两条分支后，可在这里比较结果。" :
      a.id === b.id ? "A、B 需要选择不同的存档。" : "请选共享同一主线和起点的分支。";
    return;
  }
  const start = a.origin.turn;
  const end = Math.min(a.points.at(-1).state.turn, b.points.at(-1).state.turn);
  if (comparisonTurn !== null && (comparisonTurn < start || comparisonTurn > end)) comparisonTurn = null;
  const turn = comparisonTurn ?? end;
  configure(menu, Array.from({ length: end - start + 1 }, (_, i) => [start + i, "第 " + (start + i) + " 回合"]), turn);
  menu.disabled = busy;
  const states = [pointAt(a, turn), pointAt(b, turn)];
  note.textContent = "同一第 " + start + " 回合起点 · 耗功、损伤和修复只统计分支开始后的变化。";
  const table = element("table");
  table.className = "lab-table";
  const header = element("tr");
  header.append(...["观测指标", "分支 A", "分支 B"].map(label => element("th", label)));
  const head = element("thead");
  head.append(header);
  const rows = element("tbody");
  const measurements = [
    ["累计耗功", "耗功", m => [m.work + " 功", m.work_turn]],
    ["外壳损伤", "损伤", m => [m.damage + " 次", m.damage_turn]],
    ["修复支出", "修复", m => [m.repairs + " 功 / " + m.repairs + " 储备", m.repair_turn]],
    ["子代首次独立发育", "子代发育", m => [m.independent_turn === null ? null : "第 " + m.independent_turn + " 回合", m.independent_turn]]
  ];
  for (const [label, kind, display] of measurements) {
    const row = element("tr");
    const name = element("th", label);
    name.scope = "row";
    row.append(name);
    states.forEach((p, i) => {
      const cell = element("td");
      const [value, at] = display(p.metrics);
      cell.append(metricValue(value, at, lanes[i], kind, start));
      row.append(cell);
    });
    rows.append(row);
  }
  table.append(head, rows);
  target.append(table);
}

function effectText(effect) {
  const who = effect.body === 2 ? "子代" : "亲体";
  switch (effect.kind) {
    case "moved": return "亲体迁往" + sites[effect.to] + "，携带 " + effect.material + " 物料并消耗 2 功。";
    case "damage": return who + "在" + sites[effect.site] + "损失 1 点外壳完整度。";
    case "repaired": return who + "消耗 1 储备和 1 功，修复外壳。";
    case "uptake": return who + "摄取 " + effect.amount + " 底物。";
    case "supply": return who + "向外周输送 " + effect.amount + " 储备。";
    case "conduit": return who + "形成供给索。";
    case "shell": return who + "形成完整外壳。";
    case "maintenance": return who + (effect.paid ? "完成独立维护。" : "未能维护。");
    case "released": return "芽体离体成为个体 " + effect.child + "，继承亲体参数。";
    default: return effect.kind;
  }
}

function renderInspector(preferred) {
  const lane = get("inspect-lane").value;
  const view = lane === "main" && index?.points.length ? {points:index.points} : reports[lane];
  const menu = get("inspect-turn");
  const snapshot = get("snapshot");
  const events = get("events");
  snapshot.replaceChildren();
  events.replaceChildren();
  get("verify").disabled = !view || lane === "main" || busy;
  if (!view) {
    configure(menu, [], "");
    menu.disabled = true;
    snapshot.append(element("p", "选择实验分支后，可以查看历史组织状态和事件。"));
    return;
  }
  const last = view.points.at(-1).state.turn;
  const turn = Number(preferred ?? (menu.value || last));
  configure(menu, view.points.map(p => [p.state.turn, "第 " + p.state.turn + " 回合"]), pointAt(view, turn) ? turn : last);
  menu.disabled = false;
  const point = pointAt(view, Number(menu.value));
  const cards = element("div");
  cards.className = "snapshot-grid";
  const card = (title, lines) => {
    const node = element("div");
    node.className = "snapshot-card";
    node.append(element("strong", title), ...lines.map(line => element("span", line)));
    return node;
  };
  const scope = get("scale").value;
  if (scope === "site") {
    point.state.patches.forEach((p, i) => cards.append(card(i ? "背潮湾" : "潮线浅滩", [
      "底物 " + p.food + " · 可用功 " + p.work,
      "热量 " + p.heat + " · 碎屑 " + p.debris
    ])));
  } else {
    point.state.bodies.forEach((body, i) => cards.append(card(i ? "子代" : "亲体",
      scope === "body" ? [
        sites[body.site] + " · 龄期 " + body.age,
        (body.maintained ? "维护完成" : "维护未完成") + " · 核心储备 " + body.core
      ] : [
        "摄取核心 " + body.core + " · 外周储备 " + body.distal,
        "供给索 " + (body.conduit ? "连通" : "未形成") + " · 外壳 " + body.shell + "/2"
      ])));
  }
  snapshot.append(cards);
  const isStart = !point.event || point.state.turn === view.origin?.turn;
  events.append(element("h3", isStart ? "起点快照" : "第 " + point.state.turn + " 回合 · " + actions[point.event.choice]));
  if (isStart) {
    events.append(element("p", lane === "main" ? "这是主线创世快照。" : "历史已校验，分支尚未在这一步执行自己的行动。"));
  } else {
    const list = element("ul");
    list.append(...point.event.effects.map(effect => element("li", effectText(effect))));
    events.append(list);
  }
}

async function loadLane(lane, id) {
  reports[lane] = id ? await api("/branch/" + id) : null;
  comparisonTurn = null;
  get("verification").textContent = "";
  saveSelection();
}

async function work(operation) {
  if (busy) return;
  busy = true;
  alertError(null);
  showCheckpoint();
  renderBranches();
  try { await operation(); } catch (error) { alertError(error); }
  finally { busy = false; showCheckpoint(); renderBranches(); }
}

get("checkpoint").addEventListener("change", showCheckpoint);
get("fork").addEventListener("click", () => work(async () => {
  const turn = Number(get("checkpoint").value);
  const point = index.points.find(item => item.state.turn === turn);
  let result;
  try { result = await api("/fork", { source_run: index.source_run, turn, expected: point.hash }); }
  catch (error) {
    if (error.message === "E_STALE_CHECKPOINT") await refreshIndex();
    throw error;
  }
  await refreshIndex(turn);
  const fresh = index.branches.find(meta => meta.id === result.id);
  if (matching(reports.a?.origin, fresh.origin) && !matching(reports.b?.origin, fresh.origin)) {
    await loadLane("b", result.id);
  } else {
    await loadLane("a", result.id);
    const other = index.branches.slice().reverse().find(meta => meta.id !== fresh.id && matching(meta.origin, fresh.origin));
    await loadLane("b", other?.id);
  }
}));

for (const lane of lanes) {
  get("select-" + lane).addEventListener("change", event => {
    const id = Number(event.target.value);
    work(() => loadLane(lane, id));
  });
  get("go-" + lane).addEventListener("click", () => {
    const action = get("action-" + lane).value;
    work(async () => {
      const view = reports[lane];
      const request = { id: view.id, expected: view.points.at(-1).hash, action };
      try { reports[lane] = await api("/turn", request); }
      catch (error) {
        if (error.message === "E_STALE_TURN") await loadLane(lane, view.id);
        throw error;
      }
      if (reports.a?.id && reports.a.id === reports.b?.id) reports[lane === "a" ? "b" : "a"] = reports[lane];
      get("verification").textContent = "";
    });
  });
}
get("compare-turn").addEventListener("change", event => {
  comparisonTurn = Number(event.target.value);
  renderComparison();
});
get("inspect-turn").addEventListener("change", () => renderInspector());
get("scale").addEventListener("change", () => renderInspector());
get("inspect-lane").addEventListener("change", () => {
  get("verification").textContent = "";
  renderInspector(reports[get("inspect-lane").value]?.points.at(-1).state.turn);
});
get("verify").addEventListener("click", () => work(async () => {
  const lane = get("inspect-lane").value;
  const previous = reports[lane];
  const verified = await api("/branch/" + previous.id);
  reports[lane] = verified;
  const head = verified.points.at(-1);
  get("verification").textContent = "回放一致，已核对 " + head.state.turn + " 个提交及起点哈希。";
}));

work(async () => {
  await refreshIndex();
  const latest = index.branches.at(-1);
  let remembered = [];
  try { remembered = JSON.parse(localStorage.getItem("ee.lab.selection") || "[]"); } catch { /* use latest */ }
  if (!Array.isArray(remembered)) remembered = [];
  const first = index.branches.find(meta => meta.id === remembered[0]) || latest;
  const second = index.branches.find(meta => meta.id === remembered[1]) ||
    index.branches.slice().reverse().find(meta => meta.id !== first?.id && matching(meta.origin, first?.origin));
  await loadLane("a", first?.id);
  await loadLane("b", second?.id);
});

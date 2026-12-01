"use strict";

const get = id => document.getElementById(id);
const sites = { shelf: "潮线浅滩", cove: "背潮湾" };
const actions = { observe: "继续发育", shelter: "迁往背潮湾", repair: "修复外壳", release: "释放芽体" };
const costs = {
  shelter: "完整外壳驱动运动，消耗 2 功。",
  repair: "消耗 1 外周储备和 1 功。",
  release: "消耗 3 外周储备和 2 功，芽体下回合自行摄取。"
};
const reasons = {
  E_MOVE_NEEDS_SHELL: "亲体须在浅滩，且外壳完整、维护正常。",
  E_REPAIR_NEEDS_DAMAGE: "亲体的外壳受损后才可修复。",
  E_REPAIR_NEEDS_SUPPLY: "本回合供给无法满足修复。",
  E_RELEASE_NEEDS_SHELL: "须先长出完整外壳并完成维护。",
  E_RELEASE_NEEDS_SUPPLY: "本回合外周储备达不到 3。",
  E_OFFSPRING_EXISTS: "已释放一个独立子代。",
  E_WORK: "栖地可用功不足。",
  E_CHALLENGE_COMPLETE: "本局已结算。",
  E_STALE_TURN: "存档已更新，请核对最新进度再提交。"
};

const radios = [...document.querySelectorAll("[name=action]")];
let session, busy = false, previewVersion = 0, individual = 0, part = "core";

function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

async function api(route, payload) {
  const options = payload === undefined ? {} : {
    method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload)
  };
  const response = await fetch("/api/body/" + route, options);
  const data = await response.json();
  if (!response.ok) throw new Error(data.error);
  return data;
}

function showError(error) {
  get("error").hidden = !error;
  get("error").textContent = error ? (reasons[error.message] || error.message) : "";
}

function selectAction() {
  return { id: session.id, expected: session.expected, action: radios.find(r => r.checked).value };
}

function viewBody() {
  const body = session.state.bodies[individual];
  get("child").disabled = session.state.bodies.length < 2;
  get("parent").setAttribute("aria-pressed", individual === 0);
  get("child").setAttribute("aria-pressed", individual === 1);
  get("age").textContent = sites[body.site] + " · 龄期 " + body.age;
  get("maintained").textContent = body.maintained ? "已完成维护" : (body.age ? "维护未完成" : "尚待首次维护");
  get("core-value").textContent = "储备 " + body.core;
  get("conduit-value").textContent = body.conduit ? "已连通" : "未形成";
  get("shell-value").textContent = body.shell === 0 ? "未形成" : ("完整度 " + body.shell + " / 2");
  get("conduit").dataset.state = body.conduit ? "healthy" : "missing";
  get("shell").dataset.state = ["missing", "damaged", "healthy"][body.shell];
  document.querySelector(".structure").dataset.linked = String(body.conduit);

  for (const name of ["core", "conduit", "shell"]) get(name).setAttribute("aria-pressed", name === part);
  const descriptions = {
    core: ["摄取核心", "就地将底物转成核心储备，每摄取 1 量子消耗 1 功。每回合维护消耗 1 储备，并形成碎屑。"],
    conduit: ["供给索", "由 2 核心储备长成，下一回合开始工作。每用 1 功可向外周运送最多 2 储备。"],
    shell: ["外壳", "形成需要 2 外周储备和 1 功。完整外壳支持运动和芽体释放。当前外周储备 " + body.distal + "。"]
  };
  get("part-title").textContent = descriptions[part][0];
  get("part-info").textContent = descriptions[part][1];
  get("patches").replaceChildren(...session.state.patches.map((patch, index) => {
    const site = index === 0 ? "shelf" : "cove";
    const card = document.createElement("div");
    card.className = "patch";
    card.dataset.present = site === body.site;
    card.append(text("strong", sites[site]), text("p", "底物 " + patch.food + " · 可用功 " + patch.work),
      text("p", "热 " + patch.heat + " · 碎屑 " + patch.debris));
    return card;
  }));
}

function describe(effect) {
  const who = effect.body === 2 ? "子代" : "亲体";
  switch (effect.kind) {
    case "moved": return "亲体迁往背潮湾，携带 " + effect.material + " 物料，浅滩消耗 2 功。";
    case "damage": return who + "的外壳在退潮时损失 1 完整度，材料留在浅滩。";
    case "uptake": return who + "摄取 " + effect.amount + " 底物。";
    case "supply": return who + "向外周输送 " + effect.amount + " 储备。";
    case "conduit": return who + "长成供给索。";
    case "shell": return who + "形成完整外壳。";
    case "maintenance": return who + (effect.paid ? "支付 1 储备完成维护。" : "储备不足，维护未完成。");
    case "repaired": return who + "消耗外周储备修复了外壳。";
    case "released": return "芽体离体，成为个体 " + effect.child + "，继承亲体的遗传程序。";
    default: return "";
  }
}

function viewHistory() {
  if (!session.history.length) {
    get("history").replaceChildren(text("p", "发育、损伤和繁殖会记录于此。"));
    return;
  }
  get("history").replaceChildren(...session.history.slice().reverse().map(event => {
    const turn = event.delta.turn;
    const row = document.createElement("details");
    row.open = event.revision === session.state.turn;
    row.append(text("summary", "第 " + event.revision + " 回合 · " + actions[turn.choice]),
      ...turn.effects.map(effect => text("p", describe(effect))));
    return row;
  }));
}

function render() {
  const terminal = session.outcome !== "running";
  if (!session.state.bodies[individual]) individual = 0;
  get("turn").textContent = session.state.turn + " / " + session.limit;
  get("site").textContent = sites[session.state.bodies[0].site];
  get("outcome").dataset.state = session.outcome;
  get("outcome").textContent = { running:"发育中", won:"世代延续成功", lost:"世代延续未达标" }[session.outcome];
  get("goals").replaceChildren(...[
    ["亲体供给索连通", session.goals.conduit],
    ["亲体外壳完整且能维护", session.goals.shell],
    ["子代自行摄取并建成供给索", session.goals.offspring]
  ].map(([label, ok]) => {
    const row = text("li", label);
    row.classList.toggle("met", ok);
    row.append(text("strong", ok ? "已达" : "待完成"));
    return row;
  }));
  get("tide").textContent = session.state.turn < 3
    ? "第 3 回合退潮，浅滩的外壳会受损。"
    : "退潮已过。需要修复时，先检查外周储备。";
  get("hint").textContent = terminal
    ? "查看身体年鉴，或重开一局比较另一条路线。"
    : "芽体离体后还需要至少一回合自主发育。";
  get("choices").disabled = busy || terminal;
  get("advance").disabled = busy || terminal;
  get("restart").disabled = busy;
  for (const radio of radios.slice(1)) {
    const reason = session.unavailable[radio.value];
    radio.disabled = Boolean(reason);
    if (radio.disabled && radio.checked) radios[0].checked = true;
    get(radio.value + "-note").textContent = reasons[reason] || costs[radio.value];
  }
  if (terminal) get("forecast").textContent = "本局已结算。";
  viewBody();
  viewHistory();
}

async function preview() {
  const version = ++previewVersion;
  if (!session || busy || session.outcome !== "running") return;
  const target = get("forecast");
  target.textContent = "计算对照…";
  try {
    const data = await api("preview", selectAction());
    if (version !== previewVersion) return;
    const format = state => {
      const p = state.bodies[0];
      return sites[p.site] + " · 外壳 " + p.shell + "/2 · 外周储备 " + p.distal + " · 子代 " + (state.bodies.length - 1);
    };
    target.replaceChildren(text("p", "自然 · " + format(data.natural)), text("p", "所选 · " + format(data.selected)));
  } catch (error) {
    if (version === previewVersion) target.textContent = reasons[error.message] || "暂时无法计算预览。";
  }
}

async function update(route, payload) {
  if (busy) return;
  busy = true;
  previewVersion++;
  showError(null);
  if (session) render();
  try {
    session = await api(route, payload);
    radios[0].checked = true;
    get("verification").textContent = "";
    if (route === "new") { individual = 0; part = "core"; }
  } catch (error) {
    showError(error);
    if (error.message === "E_STALE_TURN") {
      try { session = await api("session"); } catch (reloadError) { showError(reloadError); }
    }
  } finally {
    busy = false;
    if (session) render();
    preview();
  }
}

get("choices").addEventListener("change", preview);
get("advance").addEventListener("click", () => { if (session) update("turn", selectAction()); });
get("restart").addEventListener("click", () => get("reset-dialog").showModal());
get("cancel-reset").addEventListener("click", () => get("reset-dialog").close());
get("confirm-reset").addEventListener("click", () => { get("reset-dialog").close(); update("new", {}); });
get("parent").addEventListener("click", () => { if (session) { individual = 0; viewBody(); } });
get("child").addEventListener("click", () => { individual = 1; viewBody(); });
for (const name of ["core", "conduit", "shell"]) {
  get(name).addEventListener("click", () => { if (session) { part = name; viewBody(); } });
}
get("verify").addEventListener("click", async () => {
  try {
    const state = await api("replay");
    get("verification").textContent = state.hash === session?.expected
      ? "回放成功，历史与当前存档一致。" : "状态已更新，请刷新后重试。";
  } catch (error) { showError(error); }
});
update("session");

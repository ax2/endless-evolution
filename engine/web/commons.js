"use strict";

const get = id => document.getElementById(id);
const options = [...document.querySelectorAll("[name=action]")];
const names = { ridge: "山村", river: "河村" };
const cargoNames = { lesson: "护田经验", stock_report: "河村库存报告", gift: "山村赠粮", relief: "公共救济粮" };
const titles = { observe: "保持观察", teach: "派信使教学", charter: "提议救济协定", gift: "请求山村送粮" };
const knowledge = { unknown: "尚未收到经验", received: "已收到，待实践", practiced: "已实践，具备护田技能" };
const votes = { consent: "同意", retain_grain: "拒绝，需保留本村口粮", need_report: "拒绝，尚未收到河村库存报告",
  already_learned: "拒绝，已收到护田经验", already_ratified: "拒绝，协定已经生效" };

let session, busy = false, generation = 0;

function node(tag, value) {
  const item = document.createElement(tag);
  if (value !== undefined) item.textContent = value;
  return item;
}

async function request(route, payload) {
  const settings = payload === undefined ? {} : { method:"POST", headers:{"Content-Type":"application/json"},
    body:JSON.stringify(payload) };
  const response = await fetch("/api/commons/" + route, settings);
  const output = await response.json();
  if (!response.ok) throw new Error(output.error);
  return output;
}

function showError(error) {
  get("error").hidden = !error;
  get("error").textContent = error?.message === "E_STALE_TURN" ?
    "存档已有新进度，已重新读取。请确认后再提交。" : (error?.message || "");
}

function selected() {
  return { id:session.id, expected:session.expected, action:options.find(input => input.checked).value };
}

function cargoText(cargo) {
  const amount = ["gift","relief"].includes(cargo.kind) ? " " + cargo.amount + " 粮"
    : cargo.kind === "stock_report" ? "（记录 " + cargo.amount + " 粮）" : "";
  return cargoNames[cargo.kind] + amount;
}

function describe(effect) {
  switch (effect.kind) {
    case "vote": return names[effect.member] + "代表表决 · " + votes[effect.reason] + "。";
    case "declined": return "议案未获两村同意，未执行。";
    case "charter_ratified": return "救济协定生效，山村拨 " + effect.levy + " 粮入公共粮仓。";
    case "courier_provision": return names[effect.village] + "支付信使口粮 " + effect.grain + "。";
    case "dispatch": return "发出" + cargoText(effect.shipment) + "，第 " + effect.shipment.due_day + " 天抵达。";
    case "arrival": return cargoText(effect.shipment) + "已抵达" + names[effect.shipment.to] + "。";
    case "practice": return "河村用了一整天实践护田，当天停收，次日起可在涨水时收成。";
    case "harvest": return names[effect.village] + "收成 " + effect.grain + " 粮。";
    case "meals": return names[effect.village] + "分出 " + effect.served + " 份餐食，缺 " + effect.missed + " 份。";
    default: return "";
  }
}

function renderHistory() {
  if (!session.history.length) {
    get("history").replaceChildren(node("p","推进后可查看表决、送达、收成和分餐记录。"));
    return;
  }
  get("history").replaceChildren(...session.history.slice().reverse().map(event => {
    const turn = event.delta.turn;
    const box = node("details");
    box.open = event.revision === session.state.day;
    box.append(node("summary","第 " + event.revision + " 天 · " + titles[turn.choice]),
      ...turn.effects.map(effect => node("p",describe(effect))));
    return box;
  }));
}

function render() {
  if (!session) return;
  const s = session.state;
  const finished = session.outcome !== "running";
  get("day").textContent = s.day + " / " + session.limit;
  get("granary").textContent = s.granary + " 粮";
  get("water").dataset.flood = s.day >= 3;
  get("water").textContent = s.day >= 3 ? "涨水期间" : "第 3 天起涨水";
  get("charter").textContent = s.charter ? "救济协定已生效" : "救济协定尚未表决通过";
  get("report").textContent = s.report ? "议事会已收到第 " + s.report.observed_day + " 天库存报告 · 河村 " +
    s.report.grain + " 粮。" : "议事会尚未收到河村库存报告。";
  get("transit").replaceChildren(...(s.in_transit.length ? s.in_transit.map(c =>
    node("li", names[c.from] + " → " + names[c.to] + " · " + cargoText(c) + " · 第 " + c.due_day + " 天到达" +
      (c.due_day > session.limit ? "（超出本局）" : "")))
    : [node("li","当前没有在途货物或消息。")]));
  get("villages").replaceChildren(...s.villages.map((v,index) => {
    const box = node("div");
    box.className = "village";
    const stats = node("dl");
    for (const [label,value] of [["村内可用粮",v.grain],["田地余粮",v.field],["累计缺餐",v.missed]]) {
      const entry = node("div");
      entry.append(node("dt",label),node("dd",value));
      stats.append(entry);
    }
    const skill = node("p",knowledge[v.knowledge]);
    skill.className = "skill";
    box.append(node("h3",index ? "河村" : "山村"),stats,skill);
    return box;
  }));
  const goals = [
    ["两村餐食无缺口",s.villages.reduce((sum,v) => sum + v.missed,0) + " 份缺餐",session.goals.meals],
    ["河村完成护田实践",session.goals.practiced ? "已实践" : "未完成",session.goals.practiced],
    ["公共救济实际到达 2 粮",s.delivered_relief + " / 2",session.goals.relief]
  ];
  get("goals").replaceChildren(...goals.map(([label,detail,met]) => {
    const item = node("li",label);
    item.classList.toggle("met",met);
    item.append(node("strong",detail));
    return item;
  }));
  const outcome = get("outcome");
  outcome.dataset.state = session.outcome;
  outcome.textContent = { running:"议事中",won:"协作成功",lost:"协作目标未达" }[session.outcome];
  get("choices").disabled = busy || finished;
  get("advance").disabled = busy || finished;
  get("new").disabled = busy;
  get("verify").disabled = busy;
  if (finished) get("forecast").textContent = "六日已结束，可查阅议事与交割账。";
  renderHistory();
}

async function preview() {
  const version = ++generation;
  if (!session || busy || session.outcome !== "running") return;
  const forecast = get("forecast");
  forecast.textContent = "计算对照…";
  try {
    const { natural, selected: chosen, selected_turn } = await request("preview",selected());
    if (version !== generation) return;
    const description = s => "河村余粮 " + s.villages[1].grain + " · 公共粮仓 " + s.granary +
      " · 累计缺餐 " + s.villages[1].missed;
    const reasons = selected_turn.effects.filter(effect => effect.kind === "vote" || effect.kind === "declined");
    forecast.replaceChildren(node("p","自然 · " + description(natural)),
      node("p","所选 · " + description(chosen)), ...reasons.map(reason => node("p",describe(reason))));
  } catch (error) {
    if (version === generation) forecast.textContent = "预览暂不可用。";
  }
}

async function update(route,payload) {
  if (busy) return;
  busy = true;
  generation++;
  showError(null);
  render();
  try {
    session = await request(route,payload);
    options[0].checked = true;
    get("verification").textContent = "";
  } catch (error) {
    showError(error);
    if (error.message === "E_STALE_TURN") {
      try { session = await request("session"); } catch (again) { showError(again); }
    }
  } finally { busy = false; render(); preview(); }
}

get("choices").addEventListener("change",preview);
get("advance").addEventListener("click",() => { if (session) update("turn",selected()); });
get("new").addEventListener("click",() => get("restart").showModal());
get("cancel").addEventListener("click",() => get("restart").close());
get("confirm").addEventListener("click",() => { get("restart").close(); update("new",{}); });
get("verify").addEventListener("click",async () => {
  try {
    const replay = await request("replay");
    get("verification").textContent = replay.hash === session?.expected
      ? "回放一致，已核对议事和交割记录。" : "存档已更新，请刷新后重试。";
  } catch (error) { showError(error); }
});
update("session");

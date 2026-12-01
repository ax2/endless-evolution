"use strict";

const get = id => document.getElementById(id);
const designNames = { pulse: "脉冲式", buffer: "缓冲式" };
const stages = { reserved: "已预留材料", assembling: "装配中", awaiting_qc: "待质检" };
const actionNames = {
  observe: "继续一班", trial: "运行干燥台架对照", replicate: "运行潮湿台架复验",
  calibrate: "标定工艺", order: "从仓站订料", reserve: "预留材料并排产", cancel: "取消预留",
  inspect: "质检并交付样机", launch: "带完整电量离站", launch_lean: "最少电量离站（仅够一站）"
};
const reasons = { E_STALE_TURN: "存档已更新，已重新读取。", E_MATERIAL: "可用材料不足。", E_WORK: "可用功不足。",
  E_STATION_BUSY: "工位已被当前工序占用。", E_REPLICATION_REQUIRED: "须完成对照并在独立台架复验。" };

let session, design = "pulse", busy = false, version = 0;

function text(tag, value) {
  const node = document.createElement(tag);
  if (value !== undefined) node.textContent = value;
  return node;
}

function label(choice) {
  return actionNames[choice.kind] + (choice.design ? " · " + designNames[choice.design] : "");
}

function key(choice) { return choice.kind + (choice.design ? "/" + choice.design : ""); }

function stockText(stock) { return stock.plates + " 板材 · " + stock.boards + " 组件"; }

async function api(route, payload) {
  const options = payload === undefined ? {} : {
    method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify(payload)
  };
  const response = await fetch("/api/workshop/" + route,options);
  const output = await response.json();
  if (!response.ok) throw new Error(output.error);
  return output;
}

function showError(error) {
  get("error").hidden = !error;
  get("error").textContent = error ? (reasons[error.message] || error.message) : "";
}

function picked() {
  const action = session.available.find(candidate => key(candidate) === get("action").value);
  return { id:session.id, expected:session.expected, action };
}

function describe(event) {
  switch (event.kind) {
    case "dispatch": return "仓站发出 " + stockText(event.stock) + "，第 " + event.due + " 班到货。";
    case "arrival": return "货物入库 · " + stockText(event.stock) + "。";
    case "tested": {
      const sample = event.measurement;
      return designNames[event.design] + (sample.bench === "dry" ? "干燥台架" : "潮湿台架") +
        " · 基线误差 " + sample.control_error + "，方案误差 " + sample.candidate_error + "。";
    }
    case "qualified": return designNames[event.design] + "通过工艺标定，开放排产。";
    case "reserved": return "工位预留 " + stockText(event.stock) + "。";
    case "cancelled": return "取消排产，退回 " + stockText(event.returned) + "。";
    case "assembly": return event.stage === "awaiting_qc" ? "装配结束，产生 1 板材余料，等待质检。" : "装配开始。";
    case "qc_passed": return designNames[event.design] + "通过质检，可以装电离站。";
    case "launched": return "样机带 " + event.charge + " 功离站。";
    case "reading": return "样机仅用机载电量 " + event.cost + " 功取得第 " + event.station + " 站读数。";
    case "stalled": return "机载电量不足，样机停在站外。";
    default: return "";
  }
}

function evidence() {
  const record = session.state.evidence[design === "pulse" ? 0 : 1];
  for (const name of Object.keys(designNames)) get(name).setAttribute("aria-pressed",name === design);
  const rows = [["干燥对照",record.trial],["潮湿复验",record.replication]];
  get("measurements").replaceChildren(...rows.map(([bench,reading]) => {
    const row = text("tr");
    const name = text("th",bench);
    name.scope = "row";
    row.append(name,text("td",reading?.control_error ?? "—"),text("td",reading?.candidate_error ?? "—"),
      text("td",reading ? "第 " + reading.shift + " 班记录" : "待执行"));
    return row;
  }));
  get("qualification").textContent = record.qualified ? "工艺已标定，可以排产。" :
    record.replication ? "复验证据已齐，待标定工艺。" : "待完成两次测量，才能进入工艺标定。";
}

function inventory() {
  const s = session.state;
  const depot = s.transit ? ["第 " + s.transit.due + " 班到货",stockText(s.transit.stock)]
    : ["仓站库存",stockText(s.depot)];
  const job = s.job ? [stages[s.job.stage],designNames[s.job.design] + " · " + stockText(s.job.material)]
    : [s.device ? "已交付" : "空闲",s.device ? "已从工位移交样机" : "请选择可用工艺排产"];
  const device = s.device ? [
    (s.device.stalled ? "停机" : (s.device.deployed ? "离站巡检" : "质检通过")) + " · " + designNames[s.device.design],
    "机载 " + s.device.charge + " 功 · 读数 " + s.device.readings + " / 2"
  ] : ["样机尚未交付"];
  get("inventory").replaceChildren(...[
    ["工坊可用材料",[stockText(s.stock),"余料 " + s.scrap + " 板材 · 已耗散 " + s.heat + " 功"]],
    ["仓站与运输",depot],["制造工位",job],["离站样机",device]
  ].map(([heading,lines]) => {
    const card = text("div");
    card.className = "shop-card";
    card.append(text("h3",heading),...lines.map(line => text("p",line)));
    return card;
  }));
}

function history() {
  if (!session.history.length) {
    get("history").replaceChildren(text("p","推进后可查看试验、运料、制造、质检和巡检记录。"));
    return;
  }
  get("history").replaceChildren(...session.history.slice().reverse().map(event => {
    const turn = event.delta.turn;
    const row = text("details");
    row.open = event.revision === session.state.shift;
    row.append(text("summary","第 " + event.revision + " 班 · " + label(turn.choice)),
      ...(turn.effects.length ? turn.effects.map(effect => text("p",describe(effect))) : [text("p","本班无新增工序。")]));
    return row;
  }));
}

function render() {
  if (!session) return;
  const s = session.state;
  const finished = session.outcome !== "running";
  get("shift").textContent = s.shift + " / " + session.limit;
  get("work").textContent = s.work + " 功";
  get("outcome").dataset.state = session.outcome;
  get("outcome").textContent = { running:"执行中", won:"巡检交付成功", lost:"交付未达标" }[session.outcome];
  get("goals").replaceChildren(...[
    ["两次测量后标定工艺", session.goals.qualified, session.goals.qualified ? "已标定" : "待标定"],
    ["样机完成质检", session.goals.inspected, session.goals.inspected ? "已交付" : "待交付"],
    ["完成 2 次离站巡检读数", session.goals.independent,(s.device?.readings || 0) + " / 2"]
  ].map(([title,done,status]) => {
    const row = text("li",title);
    row.classList.toggle("met",done);
    row.append(text("strong",status));
    return row;
  }));
  const menu = get("action");
  const prior = menu.value;
  const choices = session.available.filter(action => !action.design || action.design === design);
  menu.replaceChildren(...choices.map(choice => {
    const opt = text("option",label(choice));
    opt.value = key(choice);
    return opt;
  }));
  if (choices.some(choice => key(choice) === prior)) menu.value = prior;
  if (!choices.length) menu.append(text("option","本局已结算"));
  menu.disabled = get("advance").disabled = finished || busy || !choices.length;
  get("new").disabled = busy;
  get("verify").disabled = busy;
  if (finished) get("forecast").textContent = s.device?.stalled ?
    "机载电量已耗尽，离站设备无法从工坊补电。" : "本局已结算，详情见实验与生产记录。";
  evidence();
  inventory();
  history();
}

async function preview() {
  const stamp = ++version;
  if (!session || busy || session.outcome !== "running") return;
  const box = get("forecast");
  box.textContent = "计算下一班…";
  try {
    const { selected, selected_turn } = await api("preview",picked());
    if (stamp !== version) return;
    const effects = selected_turn.effects.map(event => text("p",describe(event)));
    box.replaceChildren(text("p","班后库存 · " + stockText(selected.stock) + " · 工坊 " + selected.work + " 功"),
      ...(effects.length ? effects : [text("p","本班没有预定工序。")]));
  } catch (error) {
    if (stamp === version) box.textContent = reasons[error.message] || "预览暂不可用。";
  }
}

async function update(route,payload) {
  if (busy) return;
  busy = true;
  version++;
  showError(null);
  render();
  try {
    session = await api(route,payload);
    if (route === "session") {
      const state = session.state;
      design = state.device?.design || state.job?.design ||
        (state.evidence[1].trial && !state.evidence[0].trial ? "buffer" : "pulse");
    }
    get("action").value = "";
    get("verification").textContent = "";
  } catch (error) {
    showError(error);
    if (error.message === "E_STALE_TURN") {
      try { session = await api("session"); } catch (failure) { showError(failure); }
    }
  } finally { busy = false; render(); preview(); }
}

for (const id of Object.keys(designNames)) {
  get(id).addEventListener("click",() => { design = id; render(); preview(); });
}
get("action").addEventListener("change",preview);
get("advance").addEventListener("click",() => { if (session) update("turn",picked()); });
get("new").addEventListener("click",() => get("restart").showModal());
get("cancel").addEventListener("click",() => get("restart").close());
get("confirm").addEventListener("click",() => { get("restart").close(); update("new",{}); });
get("verify").addEventListener("click",async () => {
  try {
    const result = await api("replay");
    get("verification").textContent = result.hash === session?.expected ?
      "回放一致，已核对实验、生产与巡检记录。" : "存档已更新，请刷新后重试。";
  } catch (error) { showError(error); }
});
update("session");

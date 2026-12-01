"use strict";

const byId = id => document.getElementById(id);
const actionNames = {
  observe: "保持观察", close_link: "暂时关闭通道",
  shield_west: "为西湾隔热", shield_east: "为东湾隔热"
};
const regionNames = { west: "西湾", east: "东湾" };
const errorMessages = {
  E_STALE_TURN: "另一操作已经推进了存档。已重新读取最新状态，请再次确认。",
  E_NO_CREDITS: "干预额度已用尽，可以继续观察。",
  E_CHALLENGE_COMPLETE: "本局已结算，可以查看年鉴或新开一局。"
};
let session;
let selection = "west";
let busy = false;
let previewVersion = 0;
const radios = [...document.querySelectorAll("[name=action]")];
const canvas = byId("habitats");
const context = canvas.getContext("2d");

async function request(path, body) {
  const options = body === undefined ? {} : {
    method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body)
  };
  const response = await fetch(path, options);
  const data = await response.json();
  if (!response.ok) throw new Error(data.error);
  return data;
}

function showError(error) {
  const message = byId("error");
  message.hidden = !error;
  message.textContent = error ? (errorMessages[error.message] || error.message) : "";
}

function choice() {
  return { id: session.id, expected: session.expected, action: radios.find(r => r.checked).value };
}

function drawMap() {
  if (!session || !context) return;
  const { width, height } = canvas.getBoundingClientRect();
  if (!width || !height) return;
  const ratio = Math.min(window.devicePixelRatio || 1, 2);
  canvas.width = Math.round(width * ratio);
  canvas.height = Math.round(height * ratio);
  context.scale(ratio, ratio);
  context.fillStyle = "#101e2b";
  context.fillRect(0, 0, width, height);
  context.strokeStyle = "#233949";
  context.lineWidth = .5;
  for (let x = 15; x < width; x += 25) {
    context.beginPath(); context.moveTo(x, 0); context.lineTo(x, height); context.stroke();
  }
  for (let y = 12; y < height; y += 25) {
    context.beginPath(); context.moveTo(0, y); context.lineTo(width, y); context.stroke();
  }
  const middle = height * .44;
  const radius = Math.min(width * .205, height * .37);
  const centers = { west: width * .25, east: width * .75 };
  context.strokeStyle = "#5b7d8a";
  context.lineWidth = 2;
  context.setLineDash([5, 6]);
  context.beginPath(); context.moveTo(centers.west + radius * .65, middle);
  context.lineTo(centers.east - radius * .65, middle); context.stroke();
  context.setLineDash([]);
  for (const [name, x] of Object.entries(centers)) {
    const region = session.state.world.regions[name];
    const warm = Number(region.heat) >= 4;
    const light = context.createRadialGradient(x, middle, 0, x, middle, radius);
    light.addColorStop(0, warm ? "#4b3b33" : "#244e54");
    light.addColorStop(1, "#152735");
    context.fillStyle = light;
    for (let j = 7; j >= 1; j--) {
      context.beginPath();
      for (let k = 0; k <= 96; k++) {
        const angle = k * 2 * Math.PI / 96;
        const rim = radius * (j / 7) * (1 + .08 * Math.sin(3 * angle + x) + .04 * Math.cos(6 * angle));
        const px = x + rim * Math.cos(angle);
        const py = middle + rim * .82 * Math.sin(angle);
        if (!k) context.moveTo(px, py); else context.lineTo(px, py);
      }
      context.closePath();
      if (j === 7) context.fill();
      context.strokeStyle = warm ? "#725947" : "#356472";
      context.lineWidth = j === 7 && name === selection ? 2 : .7;
      context.stroke();
    }
    const cells = Object.entries(region.cells);
    for (const [index, [id, cell]] of cells.entries()) {
      const angle = index * 2.39996 + Number(id) * .28;
      const offset = cells.length === 1 ? 0 : radius * (.2 + .54 * Math.sqrt(index / cells.length));
      const px = x + offset * Math.cos(angle);
      const py = middle + offset * Math.sin(angle);
      const size = 5 + 1.3 * cell.uptake_rate;
      context.beginPath(); context.arc(px, py, size + 5, 0, 2 * Math.PI);
      context.strokeStyle = "#73efc043"; context.lineWidth = 1; context.stroke();
      context.beginPath(); context.arc(px, py, size, 0, 2 * Math.PI);
      context.fillStyle = "#39c6a3"; context.fill();
      context.beginPath(); context.arc(px + 1, py - 1, size * .38, 0, 2 * Math.PI);
      context.fillStyle = "#d9fff3"; context.fill();
    }
  }
}

function textNode(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

function renderInspector() {
  if (!session) return;
  const region = session.state.world.regions[selection];
  byId("region-name").textContent = regionNames[selection];
  byId("region-status").textContent = Number(region.heat) >= 4 ? "热量限制吸收" : "吸收正常";
  for (const button of document.querySelectorAll("[data-region]")) {
    button.setAttribute("aria-pressed", button.dataset.region === selection);
  }
  const rows = [["细胞", Object.keys(region.cells).length], ["底物", region.substrate],
    ["可用功", region.usable_work], ["热量", region.heat]];
  byId("inventory").replaceChildren(...rows.map(([label, value]) => {
    const row = document.createElement("div");
    row.append(textNode("dt", label), textNode("dd", value));
    return row;
  }));
  const cells = Object.entries(region.cells).map(([id, cell]) =>
    textNode("li", "细胞 " + id + " · 吸收率 " + cell.uptake_rate + " · 储备 " + cell.reserve));
  byId("cells").replaceChildren(...(cells.length ? cells : [textNode("li", "此区尚无细胞。")]));
  drawMap();
}

function renderHistory() {
  const container = byId("history");
  if (!session.history.length) {
    container.replaceChildren(textNode("p", "推进回合后，出生、迁移和干预会记录在这里。"));
    return;
  }
  container.replaceChildren(...session.history.slice().reverse().map(event => {
    const turn = event.delta.turn;
    const details = document.createElement("details");
    details.open = event.revision === session.state.world.revision;
    details.append(textNode("summary", "第 " + event.revision + " 回合 · " + actionNames[turn.choice]));
    for (const local of turn.tick.regions) {
      const uptake = Object.values(local.assimilations).reduce((a, b) => a + b, 0);
      details.append(textNode("p", regionNames[local.region] + " · 同化 " + uptake + " 次 · 出生 " +
        local.births.length + " · 热量限制 " + local.uptake_penalty));
      for (const birth of local.births) {
        const mutation = birth.parent_genome === birth.child_genome ? "继承原吸收率" : "发生变异";
        details.append(textNode("p", "细胞 " + birth.parent_id + " → " + birth.child_id +
          " · " + mutation + " · 子代吸收率 " + birth.child_rate));
      }
    }
    const move = turn.tick.migration;
    if (move) details.append(textNode("p", "细胞 " + move.cell_id + " 从" + regionNames[move.from] +
      "迁入" + regionNames[move.to] + "，携带 " + move.material + " 个物料量子。"));
    else if (turn.choice === "close_link") details.append(textNode("p", "本回合通道由玩家关闭。"));
    return details;
  }));
}

function render() {
  const { world, credits } = session.state;
  const { west, east } = world.regions;
  const terminal = session.outcome !== "running";
  byId("turn").textContent = world.revision + " / " + session.limit;
  byId("credits").textContent = credits + " 点";
  byId("west-count").textContent = Object.keys(west.cells).length + " 个细胞";
  byId("east-count").textContent = Object.keys(east.cells).length + " 个细胞";
  const last = session.history.at(-1)?.delta.turn;
  const move = last?.tick.migration;
  byId("corridor").textContent = move ? regionNames[move.from] + " → " + regionNames[move.to]
    : last?.choice === "close_link" ? "上回合暂停迁移" : "迁移通道";
  const outcome = byId("outcome");
  outcome.dataset.state = session.outcome;
  outcome.textContent = { running: "进行中", won: "恢复成功", lost: "恢复未达标" }[session.outcome];
  const goals = [
    ["西湾至少 2 个细胞", Object.keys(west.cells).length, 2, session.goals.west_population],
    ["东湾至少 2 个细胞", Object.keys(east.cells).length, 2, session.goals.east_population],
    ["东湾保留 4 个底物", east.substrate, 4, session.goals.east_substrate]
  ];
  byId("goals").replaceChildren(...goals.map(([label, value, target, met]) => {
    const row = textNode("li", label);
    if (met) row.className = "met";
    row.append(textNode("strong", value + " / " + target + (met ? " 已达" : "")));
    return row;
  }));
  byId("choices").disabled = terminal || busy;
  byId("advance").disabled = terminal || busy;
  byId("new").disabled = busy;
  radios.slice(1).forEach(radio => { radio.disabled = !credits; });
  if (!credits) radios[0].checked = true;
  byId("hint").textContent = session.outcome === "won" ? "两个种群已建立，东湾仍有生长余量。"
    : session.outcome === "lost" ? "查看年鉴回顾迁移时机，或新开一局试试其他方案。"
      : "第 " + session.limit + " 回合结束时结算。";
  if (terminal) byId("forecast").textContent = "本局已结算。";
  renderInspector();
  renderHistory();
}

async function preview() {
  const version = ++previewVersion;
  if (!session || busy || session.outcome !== "running") return;
  const forecast = byId("forecast");
  forecast.textContent = "计算对照…";
  try {
    const data = await request("/api/preview", choice());
    if (version !== previewVersion) return;
    const table = document.createElement("table");
    table.className = "comparison";
    const head = document.createElement("thead");
    const headings = document.createElement("tr");
    headings.append(...["指标", "自然", "所选"].map(title => textNode("th", title)));
    head.append(headings);
    const rows = [
      ["西湾细胞", v => Object.keys(v.world.regions.west.cells).length],
      ["东湾细胞", v => Object.keys(v.world.regions.east.cells).length],
      ["东湾底物", v => v.world.regions.east.substrate]
    ];
    const body = document.createElement("tbody");
    for (const [label, value] of rows) {
      const row = document.createElement("tr");
      row.append(...[label, value(data.natural), value(data.selected)].map(v => textNode("td", v)));
      body.append(row);
    }
    table.append(head, body);
    const describe = t => t.tick.migration ? regionNames[t.tick.migration.from] + "→" +
      regionNames[t.tick.migration.to] : "无";
    forecast.replaceChildren(table, textNode("p", "迁移 · 自然 " + describe(data.natural_turn) +
      " / 所选 " + describe(data.selected_turn)));
  } catch (error) {
    if (version === previewVersion) forecast.textContent = errorMessages[error.message] || "暂时无法计算预览。";
  }
}

async function change(path, body) {
  if (busy) return;
  busy = true; previewVersion++;
  showError(null);
  if (session) render();
  try {
    session = await request(path, body);
    radios[0].checked = true;
    byId("verification").textContent = "";
    if (path === "/api/new") selection = "west";
  } catch (error) {
    showError(error);
    if (error.message === "E_STALE_TURN") {
      try { session = await request("/api/session"); } catch (reloadError) { showError(reloadError); }
    }
  } finally {
    busy = false;
    if (session) render();
    preview();
  }
}

for (const button of document.querySelectorAll("[data-region]")) {
  button.addEventListener("click", () => { selection = button.dataset.region; renderInspector(); });
}
byId("choices").addEventListener("change", preview);
byId("advance").addEventListener("click", () => { if (session) change("/api/turn", choice()); });
byId("new").addEventListener("click", () => {
  byId("restart").showModal();
});
byId("cancel-restart").addEventListener("click", () => byId("restart").close());
byId("confirm-restart").addEventListener("click", () => {
  byId("restart").close();
  change("/api/new", {});
});
byId("verify").addEventListener("click", async () => {
  try {
    const result = await request("/api/replay");
    byId("verification").textContent = result.hash === session?.expected
      ? "回放成功，历史与当前存档一致。" : "回放期间状态已更新，请刷新后重试。";
  } catch (error) { showError(error); }
});
new ResizeObserver(drawMap).observe(canvas);
change("/api/session");

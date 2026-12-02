"use strict";

const node = (id) => document.getElementById(id);
const create = (tag, text) => {
  const result = document.createElement(tag);
  result.textContent = text;
  return result;
};
const format = (n) => new Intl.NumberFormat("zh-CN").format(n);
const errors = {
  E_NOVEL_MODEL: "写作模型未配置。用本机环境变量 OPENAI_API_KEY 启动游戏后可写作。",
  E_NOVEL_RANGE: "请选择已提交的演化步，单次最多 4096 步。",
  E_NOVEL_BUSY: "已有一章在排队或写作。完成后可再次提交。",
  E_NOVEL_INTERVAL: "定期连载的时间间隔须为 15–1440 分钟。",
  E_NOVEL_GENERATION: "写作请求未通过，或正文未达到发布要求。可以手动重试该区间。",
  E_NOVEL_INTERRUPTED: "上次程序退出时写作中断。可以手动重试该区间。",
  E_NOVEL_ARCHIVE: "小说存档暂不可用。演化世界仍可访问。",
};
const scale = {cell:"细胞生态", organization:"协作组织", organism:"多细胞", settlement:"聚落",
  industry:"地表工业", space:"行星际", interstellar:"星际", intergalactic:"跨星系"};
const statuses = { queued:"排队", running:"写作中", completed:"已完成", error:"生成未完成" };
const eventNames = {logistics_introduced:"启用多段星际原料转运", freight_returns_introduced:"制定原料交付期限与退运规则",
  supply_planning_introduced:"启用聚落库存监测与补给调整", supply_plan_changed:"聚落调整生产与补给",
  supply_ore_extracted:"聚落提炼应急原料", supply_route_changed:"聚落改选原料供方",
  supply_return_reported:"原料供应站发出退运确认",
  industry_learning_introduced:"聚落开始根据本地经验试验工艺", industry_trial_started:"工坊启动工艺试验",
  industry_trial_stopped:"工艺试验超时，样件转为废料", industry_benchmark:"工坊完成对照试验",
  industry_adopted:"工坊采用经过试验的工艺", industry_design_sent:"工坊发出工艺记录",
  industry_design_received:"工坊收到外地工艺记录",
  part_made:"工坊完成部件加工",
  ore_return_started:"原料启动退运", ore_returned:"供应站收回退运底物", ore_requested:"开启原料寻源",
  ore_packed:"供应站完成备料", logistics_arrived:"原料在航段交接", ore_delivered:"原料在目的地入库",
  ore_request_closed:"收到拒绝信号，关闭原料运单",
  recovery_introduced:"启用工业复产工序", recovery_started:"准备本地材料复产",
  recovery_completed:"再制部件通过检验", launchpad_rebuilt:"重建发射台",
  relief_introduced:"启用聚落互助协定", relief_used:"互助部件投入检修",
  maintenance_introduced:"设备维护制度开始记录", district_offline:"设备首次停机",
  equipment_serviced:"设备完成检修", scrap_recycled:"废料回归底物", organized:"协作组织建立",
  body_formed:"出现多细胞个体", body_budded:"多细胞亲体出芽", settlement_founded:"聚落建立",
  workshop_built:"工坊建成", facility:"发射设施建成", relay_built:"中继站启用",
  blueprint_trial:"完成蓝图试制", survey:"勘测到新天体", arrival:"迁徙者抵达", transfer_arrived:"运输或信号抵达"};
const manual = node("manual");
const schedule = node("schedule");
let currentPage;
let nextPage;
let scheduleEdited = false;
let chapterListKey;
let eventsKey;
let submitting = false;
let savingSchedule = false;
let reading = 0;
let refreshing = false;

async function api(route, body) {
  const response = await fetch("/api/novel" + route, body === undefined ? undefined : {
    method: "POST", headers: {"Content-Type":"application/json"}, body: JSON.stringify(body),
  });
  const value = await response.json();
  if (!response.ok) throw new Error(errors[value.error] || "暂时无法完成请求。");
  return value;
}

function render(data) {
  const s = data.setting;
  const model = data.model;
  const busy = data.chapters.some((c) => c.status === "queued" || c.status === "running");
  node("model").textContent = model ? model + " · 每章至少 " + format(data.minimum) + " 个汉字" : errors.E_NOVEL_MODEL;
  node("generate").disabled = !model || submitting || (currentPage === undefined && busy) || !s.tick;
  node("save-schedule").disabled = savingSchedule || (!model && !data.schedule.enabled);
  schedule.elements.enabled.disabled = !model && !data.schedule.enabled;
  if (!manual.elements.last.value && s.tick) {
    manual.elements.first.value = Math.max(1, s.tick - 799);
    manual.elements.last.value = s.tick;
  }
  for (const field of [manual.elements.first, manual.elements.last]) field.max = s.tick;
  if (!scheduleEdited) {
    schedule.elements.enabled.checked = data.schedule.enabled;
    schedule.elements.minutes.value = data.schedule.minutes;
  }
  node("schedule-status").textContent = data.schedule.enabled && !data.schedule.due
    ? "连载已暂停，原区间仍待撰写。保存设置可在下个间隔重试。"
    : data.schedule.enabled
    ? "下回从第 " + format(data.schedule.cursor + 1) + " 步取材 · " +
        new Date(data.schedule.due * 1000).toLocaleString("zh-CN") + " 后检查"
    : "定期连载已关闭。开启后需要保持游戏运行，模型调用会计费。";
  node("world-tick").textContent = "更新至第 " + format(s.tick) + " 步 · " + (scale[s.scale] || s.scale);
  node("world-facts").replaceChildren(...[
    ["天体", s.sites], ["活跃生态", s.colonies], ["聚落", s.settlements], ["已建中继站", s.relay_sites],
    ["用于检修的互助部件", s.relief_spent],
    ["本地再制合格部件", s.recovered_parts],
    ["多段转运入库原料", s.ore_delivered], ["其中跨星系", s.cross_galaxy_ore], ["退回供应站的原料", s.returned_ore],
    ["正在调整生产或补给的聚落", s.supply_adjusting],
    ["采用新工艺的聚落", s.industry_adopting],
  ].flatMap(([label,n]) => [create("dt",label),create("dd",format(n))]));
  node("setting").textContent = s.facts;
  const canonKey = JSON.stringify([s.latest,data.volumes]);
  if (canonKey !== eventsKey) {
    eventsKey = canonKey;
    node("canon-events").replaceChildren(...(s.latest.length ? s.latest.map(({tick,effect}) => {
      const site = effect.planet ?? effect.to ?? effect.at ?? effect.transfer?.to
        ?? (effect.kind === "industry_design_sent" ? effect.signal?.from : effect.signal?.to)
        ?? (["ore_packed", "ore_returned"].includes(effect.kind) ? effect.supplier : effect.buyer) ?? effect.route?.[0];
      const place = ["潮源","近邻","远星"][site] ?? (site == null ? "" : "勘测地 " + (site + 1));
      const label = effect.kind === "relief_decided"
        ? (effect.decision === "approve" ? "批准聚落互助" : "拒绝聚落互助")
        : ({relief_parts:"互助部件抵达", relief_petition:"互助申请送达"})[effect.transfer?.freight]
          ?? eventNames[effect.kind] ?? "世界状态更新";
      return create("li", "第 " + format(tick) + " 步 · " + (place ? place + " · " : "") +
        label);
    }) : [create("li","大事记随世界提交更新。")]));
    node("outline").replaceChildren(...data.outline.map(([title, description],i) => {
      const line = create("li", "");
      line.append(create("strong", title), document.createTextNode("　" + (data.volumes[i] ? "已有史料。 " : "待演进。 ") + description));
      return line;
    }));
    node("style").textContent = data.style;
  }
  const key = JSON.stringify(data.chapters);
  if (key !== chapterListKey) {
    chapterListKey = key;
    const rows = data.chapters.map((c) => {
      const item = create("li", "");
      const range = "第 " + format(c.first) + "–" + format(c.last) + " 步";
      if (c.status === "completed") {
        const button = create("button", c.title || range);
        button.type = "button";
        button.onclick = () => void readChapter(c.id);
        item.append(button);
      } else {
        item.append(create("span", statuses[c.status] || c.status));
      }
      item.append(create("small", range + (c.periodic ? " · 定期连载" : "") +
        (c.error ? " · " + (errors[c.error] || "请求中断，可手动重试。") : "")));
      return item;
    });
    node("chapters").replaceChildren(...(rows.length ? rows : [create("li","暂无已存章节。")]));
  }
  nextPage = data.next;
  node("older").hidden = nextPage == null;
  node("newest").hidden = currentPage === undefined;
}

async function refresh() {
  if (refreshing) return;
  refreshing = true;
  try {
    const page = currentPage;
    const data = await api(page === undefined ? "" : "/before/" + page);
    if (page === currentPage) render(data);
  } catch (error) {
    node("status").textContent = error.message;
  } finally {
    refreshing = false;
  }
}

async function readChapter(id) {
  const request = ++reading;
  try {
    const data = await api("/chapter/" + id);
    if (request !== reading) return;
    node("chapter-meta").textContent = "第 " + format(data.first) + "–" + format(data.last) +
      " 步 · " + format(data.length) + " 个汉字 · " + data.model;
    node("chapter-title").textContent = data.chapter.title;
    node("prose").replaceChildren(...data.chapter.paragraphs.map((paragraph) => create("p", paragraph)));
    node("references").textContent = "史料步号 " + data.chapter.references.map(format).join("、");
    node("hashes").replaceChildren(create("span", "区间起点前 " + data.before), document.createElement("br"),
      create("span", "区间结尾 " + data.after));
    node("sources").hidden = false;
    node("chapter-title").focus();
  } catch (error) {
    node("status").textContent = error.message;
  }
}

async function readPrologue() {
  const request = ++reading;
  try {
    const response = await fetch("/novel-prologue.txt");
    if (!response.ok) throw new Error("暂时无法打开序章。");
    const [title,...paragraphs] = (await response.text()).trim().split(/\r?\n\r?\n/);
    if (request !== reading) return;
    const count = (paragraphs.join("").match(/[\u3400-\u9fff]/g) || []).length;
    node("chapter-meta").textContent = "随附试读 · " + format(count) + " 个汉字";
    node("chapter-title").textContent = title;
    node("prose").replaceChildren(...paragraphs.map((paragraph) => create("p", paragraph)));
    node("sources").hidden = true;
    node("chapter-title").focus();
  } catch (error) {
    node("status").textContent = error.message;
  }
}

manual.onsubmit = async (event) => {
  event.preventDefault();
  if (submitting) return;
  submitting = true;
  node("generate").disabled = true;
  try {
    const {first,last} = manual.elements;
    await api("/jobs", {first:first.valueAsNumber,last:last.valueAsNumber});
    node("status").textContent = "写作任务已受理，进度见目录。";
    currentPage = undefined;
  } catch (error) {
    node("status").textContent = error.message;
  } finally {
    submitting = false;
    void refresh();
  }
};

schedule.oninput = () => { scheduleEdited = true; };
schedule.onsubmit = async (event) => {
  event.preventDefault();
  if (savingSchedule) return;
  savingSchedule = true;
  node("save-schedule").disabled = true;
  try {
    const {enabled,minutes} = schedule.elements;
    await api("/schedule", {enabled:enabled.checked,minutes:minutes.valueAsNumber});
    scheduleEdited = false;
    node("status").textContent = "连载设置已保存。";
  } catch (error) {
    node("status").textContent = error.message;
  } finally {
    savingSchedule = false;
    void refresh();
  }
};

node("older").onclick = () => { currentPage = nextPage; void refresh(); };
node("newest").onclick = () => { currentPage = undefined; void refresh(); };
node("prologue").onclick = () => void readPrologue();
void refresh();
setInterval(refresh, 5000);

"use strict";

const routeNetwork = (() => {
  const canvas = document.getElementById("route-network");
  const context = canvas.getContext("2d");
  const color = { migration: "#8ddec2", freight: "#f8c785", signal: "#aab6ff", relief: "#eca6a9",
    ore: "#81d8f5", returned: "#f5a47d", design: "#dec0fa" };
  const nodeColor = ["#8ddec2", "#aab6ff"];

  function freightLeg(job) {
    if (!job.leg) return null;
    const returning = job.phase === "return";
    return {from: job.route[job.cursor],
      to: job.route[job.cursor + (job.phase === "request" || returning ? 1 : -1)],
      cargo: job.phase === "cargo" || returning, returning, ...job.leg};
  }

  function render(state, selection, nameOf) {
    if (!context) return;
    const planets = state.planets;
    const leaves = [0, 0, 0];
    const depth = planets.map((p) => p.route_from == null ? 0 : 1);
    for (let i = 1; i < planets.length; i++) depth[i] += depth[planets[i].route_from];
    const top = planets.slice(0, 3).map((_, i) => 120 + i * 39);
    const positions = planets.map((p, i) => {
      if (i === 0) return {x: 47, y: 100};
      const parent = positionsForParent(planets, i);
      return {x: 47 + depth[i] * 103, y: top[parent] - (++leaves[parent] % 2) * 17};
    });
    const width = Math.max(710, 130 + 103 * Math.max(...depth));
    const height = 230;
    const dpi = Math.min(window.devicePixelRatio || 1, 2);
    if (canvas.width !== Math.round(width * dpi) || canvas.height !== Math.round(height * dpi)) {
      canvas.width = Math.round(width * dpi);
      canvas.height = Math.round(height * dpi);
      canvas.style.width = width + "px";
      canvas.style.height = height + "px";
    }
    context.setTransform(dpi, 0, 0, dpi, 0, 0);
    context.clearRect(0, 0, width, height);
    context.font = "12px system-ui, sans-serif";
    const boundary = planets.findIndex((p) => p.galaxy !== planets[0].galaxy);
    if (boundary !== -1) {
      const line = positions[boundary].x - 49;
      context.fillStyle = "#171c32";
      context.fillRect(line, 0, width - line, height);
      context.fillStyle = nodeColor[1];
      context.fillText("彼岸星系", line + 14, 27);
    }
    context.fillStyle = nodeColor[0];
    context.fillText("初星系", 18, 27);

    const trips = [
      ...state.in_transit.map((trip) => [trip, "migration"]),
      ...(state.traffic ?? []).map((trip) => [trip, trip.petition ? "relief" : trip.units ? "freight" : "signal"]),
      ...(state.logistics?.shipments ?? []).map(freightLeg).filter(Boolean).map((leg) => [leg, "ore"]),
      ...(state.design_signals ?? []).map((signal) => [signal, "design"]),
    ];
    for (let i = 1; i < planets.length; i++) {
      const p = planets[i];
      const {x, y} = positions[i];
      const origin = positions[p.route_from];
      const active = trips.some(
        ([trip]) => Math.min(trip.from, trip.to) === p.route_from && Math.max(trip.from, trip.to) === i);
      context.setLineDash(active ? [] : [5, 5]);
      context.lineWidth = 1.3;
      context.strokeStyle = active ? "#668795" : "#3a4c65";
      context.beginPath();
      context.moveTo(origin.x, origin.y);
      context.lineTo(x, y);
      context.stroke();
      context.fillStyle = "#b9c6d8";
      context.fillText(p.distance + " 步", (x + origin.x) / 2 - 14, (y + origin.y) / 2 - 7);
    }
    context.setLineDash([]);
    for (const [trip, kind] of trips) {
      const from = positions[trip.from];
      const to = positions[trip.to];
      const distance = planets[Math.max(trip.from, trip.to)].distance;
      const duration = kind === "ore" ? trip.arrives - trip.departed
        : kind === "migration" || trip.units ? distance : Math.ceil(distance / 2);
      const travel = Math.max(0, Math.min(1, 1 - (trip.arrives - state.tick) / duration));
      const x = from.x + (to.x - from.x) * travel;
      const side = (trip.from < trip.to ? -1 : 1) * (kind === "ore" ? 10 : 4);
      const y = from.y + (to.y - from.y) * travel + side;
      if (kind === "ore") {
        context.strokeStyle = context.fillStyle = trip.returning ? color.returned : color.ore;
        if (trip.cargo) context.fillRect(x - 4, y - 4, 8, 8);
        else context.strokeRect(x - 3, y - 3, 6, 6);
      } else if (kind === "relief") {
        context.beginPath();
        context.moveTo(x, y - 6);
        context.lineTo(x + 6, y);
        context.lineTo(x, y + 6);
        context.lineTo(x - 6, y);
        context.closePath();
        context.strokeStyle = context.fillStyle = color.relief;
        if (trip.units) context.fill();
        else context.stroke();
      } else {
        dot(x, y, 4, color[kind]);
      }
    }
    planets.forEach((p, i) => {
      const {x, y} = positions[i];
      const offline = (p.maintenance?.wear ?? 0) >= 12;
      const inhabited = p.cells.length || p.surface?.bodies.length;
      if (i === selection) dot(x, y, 12, "#365966");
      dot(x, y, 7, offline ? "#efa892" : inhabited ? nodeColor[p.galaxy] : "#53667f");
      context.fillStyle = "#eef1f6";
      context.fillText(nameOf(i), x - 13, y + 21);
    });
  }

  function positionsForParent(planets, i) {
    while (i > 2) i = planets[i].route_from;
    return i;
  }

  function dot(x, y, radius, fill) {
    context.beginPath();
    context.arc(x, y, radius, 0, Math.PI * 2);
    context.fillStyle = fill;
    context.fill();
  }

  return { render, freightLeg };
})();

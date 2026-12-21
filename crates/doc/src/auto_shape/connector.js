// Connector Line (FireCraft). Fireworks CS runs this when a control point is dragged or clicked.
// Everything is in the shape's own coordinates: Fireworks applies its matrix before and after.
// Control points: 0 the middle (on the middle line), 1 the start, 2 the end, 3 and 4 the corners.
// mode: quarter turns (even: across, along the upright middle line, across; odd: the other way);
// corner1, corner2: the corners' radii, signed toward the start and the end; offset1,
// offset2, height, width: as Fireworks CS6 keeps them.
(function () {
  var elem = smartShape.elem, data = elem.customData, h = elem.controlPoints, k = 0.5522847498307936;
  var mode = ((parseInt(data["mode"]) % 4) + 4) % 4, across = mode % 2 == 0;
  var s = [h[1].x, h[1].y], e = [h[2].x, h[2].y], r = [Math.abs(parseFloat(data["corner1"])), Math.abs(parseFloat(data["corner2"]))];
  var m = across ? h[0].x : h[0].y;
  function split(p) { return across ? [p[0], p[1]] : [p[1], p[0]]; }
  function at(a, b) { return across ? [a, b] : [b, a]; }
  function sign(v) { return v < 0 ? -1 : 1; }
  function round(v) { return Math.floor(v + 0.5); }
  function draw() {
    var S = split(s), E = split(e), c1 = sign(S[0] - m) * r[0], c2 = sign(E[0] - m) * r[1], way = sign(E[1] - S[1]);
    var k1 = at(m, S[1]), k2 = at(m, E[1]);
    function toward(p, q, rr) { var l = round(k * rr), d = Math.sqrt((q[0] - p[0]) * (q[0] - p[0]) + (q[1] - p[1]) * (q[1] - p[1])); return d < 1e-9 ? p : [p[0] + (q[0] - p[0]) / d * l, p[1] + (q[1] - p[1]) / d * l]; }
    var a = at(m + c1, S[1]), b = at(m, S[1] + way * r[0]), c = at(m, E[1] - way * r[1]), d = at(m + c2, E[1]);
    var list = [[s, s, s], [a, a, toward(a, k1, r[0])], [b, toward(b, k1, r[0]), b], [c, c, toward(c, k2, r[1])], [d, toward(d, k2, r[1]), d], [e, e, e]];
    var contour = elem.elements[0].contours[0];
    contour.isClosed = false;
    contour.nodes.length = 6;
    for (var i = 0; i < 6; i++) {
      var n = contour.nodes[i], q = list[i];
      n.x = q[0][0]; n.y = q[0][1]; n.predX = q[1][0]; n.predY = q[1][1]; n.succX = q[2][0]; n.succY = q[2][1];
    }
    var mid = at(m, round((S[1] + E[1]) / 2));
    h[0].x = mid[0]; h[0].y = mid[1]; h[0].name = "" + mode;
    h[1].x = s[0]; h[1].y = s[1]; h[2].x = e[0]; h[2].y = e[1];
    h[3].x = a[0]; h[3].y = a[1]; h[4].x = d[0]; h[4].y = d[1];
    var span = mode == 0 || mode == 3 ? E[1] - S[1] : S[1] - E[1];
    data["mode"] = mode; data["offset1"] = S[0] - m; data["offset2"] = E[0] - m;
    data["corner1"] = c1; data["corner2"] = c2;
    data["height"] = across ? span : -1; data["width"] = across ? -1 : span;
  }
  function drag(i, p) {
    var S = split(s), E = split(e), along = split([p.x, p.y])[0];
    if (i == 0) m = Math.max(Math.min(S[0], E[0]), Math.min(Math.max(S[0], E[0]), along));
    if (i == 1) s = [p.x, p.y];
    if (i == 2) e = [p.x, p.y];
    if (i == 3 || i == 4) {
      // Alt: this corner only; else both by as much.
      var j = i - 3, leg = j == 0 ? S[0] : E[0], most = Math.max(0, Math.min(Math.abs(S[0] - m), Math.abs(E[0] - m), Math.abs(E[1] - S[1]) / 2));
      var by = (along - m) * sign(leg - m) - r[j];
      for (var q = 0; q < 2; q++) if (!smartShape.altOptKeyDown || q == j) r[q] = Math.max(0, Math.min(most, r[q] + by));
    }
  }
  function click() {
    var S = split(s), E = split(e), c = at(m, round((S[1] + E[1]) / 2));
    function turn(p) { return [c[0] - (p[1] - c[1]), c[1] + (p[0] - c[0])]; }
    s = turn(s); e = turn(e); mode = (mode + 1) % 4; across = mode % 2 == 0; m = across ? c[0] : c[1];
  }
  var i = smartShape.currentControlPointIndex, p = smartShape.currentMousePos, down = smartShape.mouseDownPos;
  switch (smartShape.operation) {
    case "BeginDragControlPoint":
      // Fireworks CS6 fails these drags when sent while dragging: only the end counts.
      smartShape.getsDragEvents = false;
      break;
    case "DragControlPoint":
      drag(i, p);
      draw();
      break;
    case "EndDragControlPoint":
      if (p.x == down.x && p.y == down.y) { if (i == 0) click(); } else drag(i, p);
      draw();
      break;
    case "RedrawSmartShape":
      draw();
      break;
  }
})();

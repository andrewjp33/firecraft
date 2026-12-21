// Doughnut and Pie (FireCraft). Fireworks CS runs this when a control point is dragged or clicked.
// Everything is in the shape's own coordinates: Fireworks applies its matrix before and after.
// radius0: the circle's; radius1: a doughnut's hole (a pie's is 0). Control points: 0 the center
// (a click resets: a doughnut loses its hole, a pie becomes one whole disk), 1 the hole's edge,
// then the cuts on the edge: a doughnut is the sector from the first clockwise to the second (all
// of it where they meet), a pie the slices from each cut to the next.
(function () {
  var elem = smartShape.elem, data = elem.customData, h = elem.controlPoints, k = 0.5522847498307936;
  var pie = data["shapeName"] == "pie", c = [h[0].x, h[0].y];
  var r = parseFloat(data["radius0"]), hole = pie ? 0 : parseFloat(data["radius1"]);
  function angle(p) { var a = Math.atan2(p[0] - c[0], c[1] - p[1]) * 180 / Math.PI; return a < 0 ? a + 360 : a; }
  var cuts = [];
  for (var i = 2; i < h.length; i++) cuts.push(angle([h[i].x, h[i].y]));
  function on(far, deg) { var a = deg * Math.PI / 180; return [c[0] + far * Math.sin(a), c[1] - far * Math.cos(a)]; }
  function cw(deg) { var a = deg * Math.PI / 180; return [Math.cos(a), Math.sin(a)]; }
  function circle(far) {
    var list = [];
    for (var j = 0; j < 4; j++) { var p = on(far, j * 90), w = cw(j * 90), l = k * far; list.push([p, [p[0] - w[0] * l, p[1] - w[1] * l], [p[0] + w[0] * l, p[1] + w[1] * l]]); }
    return list;
  }
  function sector(from, to) {
    var span = ((to - from) % 360 + 360) % 360;
    if (span < 1e-9) span = 360;
    var parts = Math.max(1, Math.ceil(span / 90 - 1e-9)), part = span / parts, list = [];
    function edge(far, forward) {
      var l = k * far * part / 90, way = forward ? 1 : -1;
      for (var j = 0; j <= parts; j++) {
        var deg = forward ? from + j * part : to - j * part, p = on(far, deg), w = cw(deg);
        var back = j == 0 ? 0 : l, ahead = j == parts ? 0 : l;
        list.push([p, [p[0] - way * w[0] * back, p[1] - way * w[1] * back], [p[0] + way * w[0] * ahead, p[1] + way * w[1] * ahead]]);
      }
    }
    edge(hole, true);
    edge(r, false);
    return list;
  }
  function put(contour, list) {
    contour.isClosed = true;
    contour.nodes.length = list.length;
    for (var j = 0; j < list.length; j++) {
      var n = contour.nodes[j], q = list[j];
      n.x = q[0][0]; n.y = q[0][1]; n.predX = q[1][0]; n.predY = q[1][1]; n.succX = q[2][0]; n.succY = q[2][1];
    }
  }
  function draw() {
    var shapes;
    // A slice from each cut to the next; a doughnut with its two cuts together is the whole ring.
    if (!pie && cuts.length == 2 && (((cuts[1] - cuts[0]) % 360) + 360) % 360 < 1e-9) shapes = [hole > 0 ? [circle(r), circle(hole)] : [circle(r)]];
    else { shapes = []; for (var q = 0; q + 1 < cuts.length; q++) shapes.push([sector(cuts[q], cuts[q + 1])]); }
    elem.elements.length = shapes.length;
    for (var e = 0; e < shapes.length; e++) {
      var contours = elem.elements[e].contours;
      contours.length = shapes[e].length;
      for (var j = 0; j < shapes[e].length; j++) put(contours[j], shapes[e][j]);
    }
    data["radius1"] = hole;
    h.length = 2 + cuts.length;
    h[1].x = c[0] + hole; h[1].y = c[1];
    for (var j = 0; j < cuts.length; j++) { var p = on(r, cuts[j]); h[j + 2].x = p[0]; h[j + 2].y = p[1]; }
  }
  function reset() { if (pie) cuts = [0, 0]; else { hole = 0; cuts.length = 2; } }
  function drag(i, p) {
    var right = p.x - c[0];
    if (i == 0) { if (pie) reset(); else hole = right > 0 ? Math.min(right + 1, r) : 0; }
    if (i == 1 && !pie) hole = Math.max(0, Math.min(r, right));
    if (i >= 2 && smartShape.altOptKeyDown) {
      // Alt adds a cut where the pointer is, in order round from the first; the one dragged stays.
      var add = angle([p.x, p.y]), past = function (d) { return ((d - cuts[0]) % 360 + 360) % 360; }, at = cuts.length;
      for (var u = 1; u < cuts.length; u++) if (past(cuts[u]) > past(add) || past(cuts[u]) < 1e-9) { at = u; break; }
      cuts.splice(at, 0, add);
      return;
    }
    if (i >= 2) {
      // A pie's cut doesn't go past the cuts on either side of it.
      var n = cuts.length, j = i - 2, to = angle([p.x, p.y]), prev = cuts[(j + n - 1) % n], next = cuts[(j + 1) % n];
      var room = ((next - prev) % 360 + 360) % 360;
      if (!pie || room < 1e-9 || ((to - prev) % 360 + 360) % 360 <= room) cuts[j] = to;
    }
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
      if (p.x == down.x && p.y == down.y) { if (i == 0) reset(); } else drag(i, p);
      draw();
      break;
    case "RedrawSmartShape":
      draw();
      break;
  }
})();

// Measure Tool (FireCraft). Fireworks CS runs this when a control point is dragged. Everything is
// in the shape's own coordinates: Fireworks applies its matrix before and after.
// x1, y1, x2, y2: its ends (control points 0 and 1); control points 2 and 3, on the line, move it
// all. One path (the line in two parts, an arrowhead and a tick at each end) and a text, the
// length, in a gap in the middle (the parts inside the ends when there's room, else outside).
(function () {
  var elem = smartShape.elem, data = elem.customData, h = elem.controlPoints;
  var a = [h[0].x, h[0].y], b = [h[1].x, h[1].y];
  // How far the line was moved across itself from the points it measures: the start's tick
  // reaches 15 past the line one way and past the point the other.
  function normal() {
    var len = Math.max(1e-9, Math.sqrt((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])));
    return [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
  }
  var offset = 0, ticks = elem.elements[0].contours[4];
  if (ticks && ticks.nodes.length == 2) {
    var n0 = normal(), t0 = ticks.nodes[0], t1 = ticks.nodes[1];
    offset = -(((t0.x - a[0]) * n0[0] + (t0.y - a[1]) * n0[1]) + ((t1.x - a[0]) * n0[0] + (t1.y - a[1]) * n0[1]));
  }
  function draw() {
    var len = Math.sqrt((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])), f = Math.max(len, 1e-9);
    var v = [(b[0] - a[0]) / f, (b[1] - a[1]) / f], n = [-v[1], v[0]];
    function at(p, along, across) { return [p[0] + along * v[0] + across * n[0], p[1] + along * v[1] + across * n[1]]; }
    var room = (len - 60) / 2, r = room > 6.928 ? room : -15, s = r > 0 ? 1 : -1, hd = 6.928 * s;
    var parts = [[a, at(a, r, 0)], [b, at(b, -r, 0)], [at(a, hd, 4 * s), a, at(a, hd, -4 * s)], [at(b, -hd, -4 * s), b, at(b, -hd, 4 * s)],
      [at(a, 0, Math.max(15, 15 - offset)), at(a, 0, Math.min(-15, -15 - offset))],
      [at(b, 0, Math.max(15, 15 - offset)), at(b, 0, Math.min(-15, -15 - offset))]];
    var contours = elem.elements[0].contours;
    contours.length = 6;
    for (var c = 0; c < 6; c++) {
      var nodes = contours[c].nodes, list = parts[c];
      contours[c].isClosed = false;
      nodes.length = list.length;
      for (var j = 0; j < list.length; j++) {
        var q = nodes[j]; q.x = list[j][0]; q.y = list[j][1]; q.predX = q.x; q.predY = q.y; q.succX = q.x; q.succY = q.y;
      }
    }
    var shown = Math.floor(len + 0.5);
    h[0].x = a[0]; h[0].y = a[1]; h[1].x = b[0]; h[1].y = b[1];
    var c2 = at(a, r, 0), c3 = at(b, -r, 0);
    h[2].x = c2[0]; h[2].y = c2[1]; h[3].x = c3[0]; h[3].y = c3[1];
    h[0].toolTip = h[1].toolTip = "Length: " + shown + " px";
    data["x1"] = a[0]; data["y1"] = a[1]; data["x2"] = b[0]; data["y2"] = b[1];
    var text = elem.elements[1];
    if (text && text.textChars !== undefined) {
      text.textChars = shown + " px";
      text.rawLeft = Math.floor((a[0] + b[0]) / 2 - 30 + 0.5);
      text.rawTop = Math.floor((a[1] + b[1]) / 2 - 8 + 0.5);
    }
  }
  function drag(i, p, down) {
    // Shift: in steps of 45 degrees from the other end, the larger distance kept.
    function snap(o, q) {
      if (!smartShape.shiftKeyDown) return q;
      var dx = q[0] - o[0], dy = q[1] - o[1], far = Math.max(Math.abs(dx), Math.abs(dy));
      var step = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * Math.PI / 4;
      var unit = function (v) { return v > 0.5 ? 1 : v < -0.5 ? -1 : 0; };
      return [o[0] + unit(Math.cos(step)) * far, o[1] + unit(Math.sin(step)) * far];
    }
    if (i == 0) a = snap(b, [p.x, p.y]);
    if (i == 1) b = snap(a, [p.x, p.y]);
    if (i == 2 || i == 3) {
      // Across the line only.
      var n = normal(), d = (p.x - down.x) * n[0] + (p.y - down.y) * n[1];
      a = [a[0] + d * n[0], a[1] + d * n[1]]; b = [b[0] + d * n[0], b[1] + d * n[1]];
      offset += d;
    }
  }
  switch (smartShape.operation) {
    case "BeginDragControlPoint":
      // Only where the drag ends counts (and Fireworks CS6 fails drags sent while dragging).
      smartShape.getsDragEvents = false;
      break;
    case "EndDragControlPoint":
      drag(smartShape.currentControlPointIndex, smartShape.currentMousePos, smartShape.mouseDownPos);
      draw();
      break;
    case "RedrawSmartShape":
      draw();
      break;
  }
})();

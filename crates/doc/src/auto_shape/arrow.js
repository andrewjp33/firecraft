// Arrow (FireCraft). Fireworks CS runs this when a control point is dragged. Everything is in the
// shape's own coordinates: Fireworks applies its matrix before and after.
// width: from the tail's left to the shaft's end; height: the tail's; thickness: the shaft's (and
// the tail's width); roundness: the top left corner's; arrowWidth: the head's height; arrowTip:
// the tip from the shaft's end; arrowLength: the head's back pulled back over the shaft. The tail's
// left and the shaft's top are control point 0 less the roundness.
(function () {
  var elem = smartShape.elem, data = elem.customData, h = elem.controlPoints, k = 0.5522847498307936;
  function v(key) { return parseFloat(data[key]); }
  var a = { r: v("roundness"), x: h[0].x - v("roundness"), top: h[0].y, w: v("width"), h: v("height"), t: v("thickness"),
    head: v("arrowWidth"), tip: v("arrowTip"), back: v("arrowLength") };
  function draw() {
    var x = a.x, top = a.top, t = a.t, r = a.r, end = x + a.w, mid = top + t / 2, back = end - a.back, half = a.head / 2;
    // Rounded further than the shaft is thick, the inner corner rounds too, by the rest.
    var ri = Math.max(0, r - t), r2 = t + ri;
    var list = [[[x + r, top], [x + r - k * r, top], [x + r, top]], [end, top], [back, mid - half], [end + a.tip, mid], [back, mid + half],
      [end, top + t], [[x + r2, top + t], [x + r2, top + t], [x + r2 - k * ri, top + t]], [[x + t, top + r2], [x + t, top + r2 - k * ri], [x + t, top + r2]],
      [x + t, top + a.h], [x, top + a.h], [[x, top + r], [x, top + r], [x, top + r - k * r]]];
    var nodes = elem.elements[0].contours[0].nodes;
    nodes.length = 11;
    for (var i = 0; i < 11; i++) {
      var q = list[i], n = nodes[i];
      if (typeof q[0] == "number") q = [q, q, q];
      n.x = q[0][0]; n.y = q[0][1]; n.predX = q[1][0]; n.predY = q[1][1]; n.succX = q[2][0]; n.succY = q[2][1];
    }
    var at = [[x + r, top], [x + t, top + a.h], [end, mid], [x + t / 2, top + a.h], [back, mid - half], [end + a.tip, mid]];
    for (i = 0; i < 6; i++) { h[i].x = at[i][0]; h[i].y = at[i][1]; }
    data["width"] = a.w; data["height"] = a.h; data["thickness"] = t; data["roundness"] = r;
    data["arrowWidth"] = a.head; data["arrowTip"] = a.tip; data["arrowLength"] = a.back;
  }
  function drag(i, p, down) {
    var dx = p.x - down.x, dy = p.y - down.y, right = a.x + a.w, bottom = a.top + a.h, t = a.t;
    // Up to the thickness; from there on (a second drag), up to the length and the tail's height.
    if (i == 0) a.r = Math.max(0, Math.min(a.r >= t ? Math.min(a.w, a.h) : Math.min(t, a.h), p.x - a.x));
    if (i == 1) {
      var d = Math.max((1 - t) / 2, Math.min(dx, a.h - t));
      a.x -= d; a.top -= d; a.w += d; a.h += d; a.t += 2 * d;
      if (a.r <= t) a.r = Math.min(a.r, a.t);
    }
    if (i == 2) { a.w = Math.max(t, a.w + dx); var top = Math.min(a.top + dy, bottom - t); a.h = bottom - top; a.top = top; }
    if (i == 3) { a.x = Math.min(a.x + dx, right - t); a.w = right - a.x; a.h = Math.max(t, a.h + dy); }
    if (i == 4) { a.head = Math.max(0, a.head - 2 * dy); a.back = Math.max(0, Math.min(a.w, a.back - dx)); }
    if (i == 5) a.tip = Math.max(0, a.tip + dx);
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

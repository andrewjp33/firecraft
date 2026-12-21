// L-Shape (FireCraft). Fireworks CS runs this when a control point is dragged. Everything is in the
// shape's own coordinates: Fireworks applies its matrix before and after.
// width, height: the L's box; thickness: its arm's and leg's; roundness: its outer corner's radius.
// The box's top left is control point 0 less the roundness.
(function () {
  var elem = smartShape.elem, data = elem.customData, handles = elem.controlPoints, k = 0.5522847498307936;
  function value(key) { return parseFloat(data[key]); }
  var x = handles[0].x - value("roundness"), y = handles[0].y;
  function corner(n, p) { n.x = p[0]; n.y = p[1]; n.predX = p[0]; n.predY = p[1]; n.succX = p[0]; n.succY = p[1]; }
  function draw() {
    var w = value("width"), h = value("height"), t = value("thickness"), r = value("roundness");
    var nodes = elem.elements[0].contours[0].nodes, x1 = x + w, y1 = y + h;
    nodes.length = 8;
    corner(nodes[0], [x + r, y]); nodes[0].predX = x + r - k * r;
    corner(nodes[1], [x1, y]);
    corner(nodes[2], [x1, y + t]);
    // Rounded further than it is thick, the inner corner rounds too, by the rest.
    var ri = Math.max(0, r - t);
    corner(nodes[3], [x + t + ri, y + t]); nodes[3].succX = x + t + ri - k * ri;
    corner(nodes[4], [x + t, y + t + ri]); nodes[4].predY = y + t + ri - k * ri;
    corner(nodes[5], [x + t, y1]);
    corner(nodes[6], [x, y1]);
    corner(nodes[7], [x, y + r]); nodes[7].succY = y + r - k * r;
    var at = [[x + r, y], [x + t, y1], [x1, y + t / 2], [x + t / 2, y1]];
    for (var i = 0; i < 4; i++) { handles[i].x = at[i][0]; handles[i].y = at[i][1]; }
  }
  function drag(i, p) {
    var w = value("width"), h = value("height"), t = value("thickness"), r = value("roundness");
    var right = x + w, bottom = y + h;
    // Up to the thickness; from there on (a second drag), up to the shorter side.
    if (i == 0) data["roundness"] = Math.max(0, Math.min(r >= t ? Math.min(w, h) : Math.min(t, Math.min(w, h)), p.x - x));
    if (i == 1) {
      // The L grows out to the top and left (its right and bottom stay), twice as thick.
      var d = Math.max((1 - t) / 2, Math.min(p.x - (x + t), Math.min(w - t, h - t)));
      x -= d; y -= d; data["width"] = w + d; data["height"] = h + d; data["thickness"] = t + 2 * d;
      if (r <= t) data["roundness"] = Math.min(r, t + 2 * d);
    }
    if (i == 2) {
      data["width"] = Math.max(t, p.x - x);
      y = Math.min(p.y - t / 2, bottom - t);
      data["height"] = bottom - y;
    }
    if (i == 3) {
      x = Math.min(p.x - t / 2, right - t);
      data["width"] = right - x;
      data["height"] = Math.max(t, p.y - y);
    }
  }
  switch (smartShape.operation) {
    case "BeginDragControlPoint":
      smartShape.getsDragEvents = true;
      break;
    case "DragControlPoint":
    case "EndDragControlPoint":
      drag(smartShape.currentControlPointIndex, smartShape.currentMousePos);
      draw();
      break;
    case "RedrawSmartShape":
      draw();
      break;
  }
})();

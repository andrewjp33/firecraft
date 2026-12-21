// Spiral (FireCraft). Fireworks CS runs this when a control point is dragged or clicked. Everything
// is in the shape's own coordinates: Fireworks applies its matrix before and after.
// radius: where it ends; c2y: its winding, from -1 (tight) to 1 (loose), where control point 2 is
// up and down its left side; clockwise. Control point 0, the center, is named open or closed and
// switches between them; 1, hidden, is the end.
(function () {
  var elem = smartShape.elem, data = elem.customData, handles = elem.controlPoints, k = 0.5522847498307936;
  var c = { x: handles[0].x, y: handles[0].y }, quarter = Math.PI / 2;
  function value(key) { return parseFloat(data[key]); }
  function draw() {
    var radius = value("radius"), wind = Math.max(-1, Math.min(1, value("c2y")));
    var way = data["clockwise"] == "false" || data["clockwise"] === false ? -1 : 1;
    var closed = handles[0].name == "closed";
    var b = (Math.log((1 - wind) / 2 * 9 + 1) / Math.log(12) * 39 + 50) * Math.PI / 180, grow = 1 / Math.tan(b);
    var end = Math.log(radius / 0.5) / grow, quarters = Math.max(1, Math.ceil(end / quarter - 1e-9));
    var part = end / quarter - (quarters - 1), last = k * part * radius, q = Math.exp(quarter * grow);
    function far(t) { return 0.5 * Math.exp(t * grow); }
    var list = [];
    function at(t, back, ahead) {
      var r = far(t), x = c.x + r * Math.cos(t), y = c.y + way * r * Math.sin(t);
      var fx = Math.cos(t + b), fy = way * Math.sin(t + b);
      list.push([x, y, x - fx * back, y - fy * back, x + fx * ahead, y + fy * ahead]);
    }
    for (var i = 0; i < quarters; i++) {
      var t = i * quarter;
      at(t, i == 0 ? 0 : k * far(t), i + 1 == quarters ? last : k * far(t));
    }
    at(end, last, 0);
    var tip = list[list.length - 1];
    var inside = end - 2 * Math.PI;
    if (closed && inside > 0) {
      at(inside, 0, 0);
      var n = list[list.length - 1], fx = Math.cos(inside + b), fy = way * Math.sin(inside + b), l = last / Math.pow(q, 4);
      n[4] = n[0] - fx * l; n[5] = n[1] - fy * l;
      var from = 0;
      for (i = 0; i < quarters; i++) if (i * quarter < inside - 1e-9) from = i;
      for (i = from; i >= 0; i--) {
        var u = i * quarter;
        at(u, -(i == from ? last / Math.pow(q, 5) : k * far(u)), -(i == 0 ? 0 : k * far(u)));
      }
    }
    var contour = elem.elements[0].contours[0], nodes = contour.nodes;
    contour.isClosed = closed;
    nodes.length = list.length;
    for (i = 0; i < list.length; i++) {
      var m = nodes[i], p = list[i];
      m.x = p[0]; m.y = p[1]; m.predX = p[2]; m.predY = p[3]; m.succX = p[4]; m.succY = p[5];
    }
    handles[1].x = tip[0]; handles[1].y = tip[1];
    handles[2].x = c.x - radius; handles[2].y = c.y + radius * wind;
    handles[2].toolTip = "Turns: " + Math.round(end / (2 * Math.PI));
  }
  var i = smartShape.currentControlPointIndex;
  switch (smartShape.operation) {
    case "BeginDragControlPoint":
      // Fireworks CS6 fails a drag of the center's control point when it is sent while dragging.
      smartShape.getsDragEvents = i != 0;
      break;
    case "DragControlPoint":
    case "EndDragControlPoint":
      if (i == 2) data["c2y"] = Math.max(-1, Math.min(1, (smartShape.currentMousePos.y - c.y) / value("radius")));
      if (i == 0 && smartShape.operation == "EndDragControlPoint") handles[0].name = handles[0].name == "closed" ? "open" : "closed";
      draw();
      break;
    case "RedrawSmartShape":
      draw();
      break;
  }
})();

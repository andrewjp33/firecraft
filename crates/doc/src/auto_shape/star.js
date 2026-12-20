// Star (FireCraft). Fireworks CS runs this when a control point is dragged. Everything is in the
// shape's own coordinates: Fireworks applies its matrix before and after.
// radius0, radius1: how far the points and the corners between them are from the center;
// round0, round1: how far their anchors are drawn (different: rounded); nodes: the number of points.
(function () {
  var elem = smartShape.elem, data = elem.customData, handles = elem.controlPoints;
  function value(k) { return parseFloat(data[k]); }
  function put(i, x, y) { handles[i].x = x; handles[i].y = y; }
  var c = { x: handles[5].x, y: handles[5].y };
  function draw() {
    var n = parseInt(data["nodes"]), step = Math.PI / n, i;
    var r = [value("radius0"), value("radius1")], q = [value("round0"), value("round1")];
    var nodes = elem.elements[0].contours[0].nodes;
    nodes.length = 2 * n;
    for (i = 0; i < 2 * n; i++) {
      var k = i % 2, a = i * step - Math.PI / 2, s = Math.sin(a), t = Math.cos(a), o = r[1 - k], h = 0;
      if (Math.abs(q[k] - r[k]) > 0.00001) {
        var side = k == 0 ? r[0] - o * Math.cos(step) : o * Math.cos(step) - r[1];
        if (Math.abs(side) > 0.001 * Math.max(r[0], r[1])) h = (q[k] - r[k]) * o * Math.sin(step) / side * (k == 0 ? 1 : -1);
      }
      var x = c.x + q[k] * t, y = c.y + q[k] * s;
      nodes[i].x = x; nodes[i].y = y;
      nodes[i].predX = x - h * s; nodes[i].predY = y + h * t;
      nodes[i].succX = x + h * s; nodes[i].succY = y - h * t;
    }
    var big = Math.max(r[0], r[1]);
    put(0, c.x, c.y - r[0]);
    put(1, c.x + r[1] * Math.sin(step), c.y - r[1] * Math.cos(step));
    put(2, c.x + q[0] * Math.sin(2 * step), c.y - q[0] * Math.cos(2 * step));
    put(3, c.x + q[1] * Math.sin(3 * step), c.y - q[1] * Math.cos(3 * step));
    put(4, c.x - big, c.y + big - (n - 3) * 2 * big / 47);
    handles[4].name = "" + n;
    handles[4].toolTip = "Points: " + n;
  }
  function drag(i, p) {
    var far = Math.sqrt((p.x - c.x) * (p.x - c.x) + (p.y - c.y) * (p.y - c.y));
    if (i == 0 || i == 1) {
      data["round" + i] = value("round" + i) + far - value("radius" + i);
      data["radius" + i] = far;
    }
    if (i == 2) data["round0"] = far;
    if (i == 3) data["round1"] = far;
    if (i == 4) {
      var big = Math.max(value("radius0"), value("radius1"));
      var n = Math.floor(3 + (c.y + big - p.y) * 47 / (2 * big) + 0.000001);
      data["nodes"] = Math.max(3, Math.min(50, n));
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

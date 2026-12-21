// Arrow Line (FireCraft). Fireworks CS runs this when a control point is dragged or clicked.
// Everything is in the shape's own coordinates: Fireworks applies its matrix before and after.
// x1, y1, x2, y2: its ends (control points 0 and 1); t1, t2: each end's head, first in a list of
// the heads a click goes through: None, Head1 (open), Head2 (filled), Tail, Box. Paths: the line,
// the start's head, the end's head.
(function () {
  var elem = smartShape.elem, data = elem.customData, handles = elem.controlPoints;
  var heads = ["None", "Head1", "Head2", "Tail", "Box"];
  function head(k) { var h = ("" + data[k]).split(",")[0]; for (var i = 0; i < 5; i++) if (heads[i] == h) return i; return 0; }
  function setHead(k, i) { data[k] = heads[i] + ",None,Head1,Head2,Tail,Box"; }
  function set(contour, list, closed) {
    contour.isClosed = closed;
    contour.nodes.length = list.length;
    for (var i = 0; i < list.length; i++) {
      var n = contour.nodes[i], p = list[i];
      n.x = p[0]; n.y = p[1]; n.predX = p[0]; n.predY = p[1]; n.succX = p[0]; n.succY = p[1];
    }
  }
  function draw() {
    var e = [[handles[0].x, handles[0].y], [handles[1].x, handles[1].y]], i;
    data["x1"] = e[0][0]; data["y1"] = e[0][1]; data["x2"] = e[1][0]; data["y2"] = e[1][1];
    set(elem.elements[0].contours[0], e, false);
    var len = Math.max(1e-9, Math.sqrt((e[1][0] - e[0][0]) * (e[1][0] - e[0][0]) + (e[1][1] - e[0][1]) * (e[1][1] - e[0][1])));
    var v = [(e[1][0] - e[0][0]) / len, (e[1][1] - e[0][1]) / len];
    for (i = 0; i < 2; i++) {
      var p = e[i], u = i == 1 ? v : [-v[0], -v[1]], n = [-u[1], u[0]], type = head(i == 0 ? "t1" : "t2");
      var at = function (a, b) { return [p[0] + a * u[0] + b * n[0], p[1] + a * u[1] + b * n[1]]; };
      var turn = function (a, b) { return [p[0] + a * v[0] - b * v[1], p[1] + a * v[1] + b * v[0]]; };
      var list = [p, p, p], closed = false;
      if (type == 1 || type == 2) { list = [at(-8.66, -5), p, at(-8.66, 5)]; closed = type == 2; }
      if (type == 3) { list = [at(7.071, 7.071), p, at(7.071, -7.071), at(-7.929, -7.071), at(-20, 0), at(-7.929, 7.071)]; closed = true; }
      if (type == 4) { list = [turn(-3.536, -3.536), turn(-3.536, 3.536), turn(3.536, 3.536), turn(3.536, -3.536)]; closed = true; }
      var path = elem.elements[i + 1];
      set(path.contours[0], list, closed);
      // Fireworks CS6 takes only whole brushes and fills: the line's brush, a full solid fill.
      var a = path.pathAttributes;
      a.brush = type == 0 ? null : elem.elements[0].pathAttributes.brush;
      a.brushColor = "#000000";
      a.fill = type < 2 ? null : { category: "fc_Solid", ditherColors: ["#000000", "#000000"], edgeType: "antialiased", feather: 0,
        gradient: null, name: "fn_Normal", pattern: null, shape: "solid", stampingMode: "blend opaque", textureBlend: 0, webDitherTransparent: false };
      path.pathAttributes = a;
      handles[i].toolTip = "Head: " + (type + 1) + " of 5";
    }
  }
  var i = smartShape.currentControlPointIndex, p = smartShape.currentMousePos, down = smartShape.mouseDownPos;
  switch (smartShape.operation) {
    case "BeginDragControlPoint":
      // Fireworks CS6 fails these drags when sent while dragging: only the end counts.
      smartShape.getsDragEvents = false;
      break;
    case "DragControlPoint":
    case "EndDragControlPoint":
      if (i < 2) {
        var still = p.x == down.x && p.y == down.y;
        if (still && smartShape.operation == "EndDragControlPoint") setHead(i == 0 ? "t1" : "t2", (head(i == 0 ? "t1" : "t2") + 1) % 5);
        if (!still) {
          var o = handles[1 - i], q = [p.x, p.y];
          // Shift: in steps of 45 degrees from the other end, the larger distance kept.
          if (smartShape.shiftKeyDown) {
            var dx = p.x - o.x, dy = p.y - o.y, far = Math.max(Math.abs(dx), Math.abs(dy));
            var step = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * Math.PI / 4;
            var unit = function (v) { return v > 0.5 ? 1 : v < -0.5 ? -1 : 0; };
            q = [o.x + unit(Math.cos(step)) * far, o.y + unit(Math.sin(step)) * far];
          }
          handles[i].x = q[0]; handles[i].y = q[1];
        }
      }
      draw();
      break;
    case "RedrawSmartShape":
      draw();
      break;
  }
})();

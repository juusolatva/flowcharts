#include "graphlayout.h"

#include <QJsonArray>
#include <QSet>
#include <cmath>

namespace flowcharts {

namespace {

// Graphviz "llx,lly,urx,ury", flipped so that y grows downwards as in Qt.
bool parseBounds(const QString &text, QRectF &bounds) {
    QVector<qreal> bb;
    for (const auto &part : text.split(',')) {
        bool ok = false;
        const qreal coordinate = part.toDouble(&ok);
        if (!ok || !std::isfinite(coordinate) || qAbs(coordinate) > 1e9)
            break;
        bb.append(coordinate);
    }
    if (bb.size() != 4 || bb[2] < bb[0] || bb[3] < bb[1])
        return false;
    bounds = QRectF(bb[0], -bb[3], bb[2] - bb[0], bb[3] - bb[1]);
    return true;
}

// Graphviz lists the clusters first, then the nodes, which must have unique names.
bool parseObjects(const QJsonArray &objects, int clusters, GraphLayout &parsed, QString &error) {
    QSet<QString> names;
    for (int i = 0; i < objects.size(); ++i) {
        const auto object = objects[i].toObject();
        Drawing drawing;
        if (!parseDrawing(object, drawing, error))
            return false;
        if (i < clusters) {
            parsed.decorations.append(drawing);
            continue;
        }
        const auto name = object["name"].toString();
        if (name.isEmpty() || names.contains(name)) {
            error = "Invalid or duplicate node name in Graphviz layout";
            return false;
        }
        names.insert(name);
        parsed.nodes.append({name, drawing, {}});
    }
    return true;
}

} // namespace

bool parseLayout(const QJsonObject &json, GraphLayout &graph, QString &error) {
    GraphLayout parsed;
    if (!parseBounds(json["bb"].toString(), parsed.bounds)) {
        error = "Invalid Graphviz bounding box";
        return false;
    }
    if (!parseObjects(json["objects"].toArray(), json["_subgraph_cnt"].toInt(), parsed, error))
        return false;
    for (const auto &value : json["edges"].toArray()) {
        Drawing drawing;
        if (!parseDrawing(value.toObject(), drawing, error))
            return false;
        parsed.edges.append(drawing);
    }
    graph = std::move(parsed);
    return true;
}

void markCalls(GraphLayout &graph, const QSet<QString> &ids) {
    for (auto &node : graph.nodes) {
        if (!ids.contains(node.id))
            continue;
        for (auto &primitive : node.drawing.primitives)
            primitive.font.setUnderline(primitive.isText);
    }
}

} // namespace flowcharts

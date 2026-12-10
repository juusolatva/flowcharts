#pragma once

#include "drawing.h"

#include <QSet>

namespace flowcharts {

struct GraphNode {
    QString id;
    Drawing drawing;
    QString tooltip; // plain text; none when empty
};
struct GraphLayout {
    QRectF bounds;
    QVector<GraphNode> nodes;
    QVector<Drawing> edges;
    QVector<Drawing> decorations;
};

bool parseLayout(const QJsonObject &json, GraphLayout &graph, QString &error);

// Underlines the labels of the nodes named, as the browser marks nodes with linked calls.
void markCalls(GraphLayout &graph, const QSet<QString> &ids);

} // namespace flowcharts

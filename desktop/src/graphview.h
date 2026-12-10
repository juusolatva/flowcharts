#pragma once

#include "graphlayout.h"

#include <QGraphicsView>
#include <QHash>

#include <optional>

namespace flowcharts {

class GraphView : public QGraphicsView {
    Q_OBJECT
public:
    explicit GraphView(QWidget *parent = nullptr);
    void setGraph(const GraphLayout &graph, const QString &key);
    // Shows a message instead of a chart. The chart's view comes back if it is drawn next.
    void clearGraph(const QString &message = {});
    void forgetView() { m_parked.reset(); }
    QString message() const { return m_message; }
    void selectNode(const QString &id);
    QString selectedNode() const;
    QString chartKey() const { return m_key; }
    void fitGraph();
    void zoom(qreal factor);
signals:
    void nodeSelected(const QString &id);
    void nodeActivated(const QString &id);

protected:
    void wheelEvent(QWheelEvent *event) override;
    void mouseDoubleClickEvent(QMouseEvent *event) override;
    void drawForeground(QPainter *painter, const QRectF &rect) override;

private:
    // What the user saw of a chart, kept while a message replaces it.
    struct View {
        QString key;
        QTransform transform;
        QPointF center;
        QString selection;
    };
    std::optional<View> viewToKeep(const QString &key);
    void populate(const GraphLayout &graph, const QString &key);
    QPointF viewCenter() const;
    void restore(const View &view);

    QHash<QString, QGraphicsItem *> m_nodes;
    QString m_key;
    QString m_message;
    std::optional<View> m_parked; // the last chart shown, until another one is drawn
};

} // namespace flowcharts

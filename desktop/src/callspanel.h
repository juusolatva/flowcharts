#pragma once

#include "workspace.h"

#include <QWidget>

class QLabel;
class QTreeWidget;
class QTreeWidgetItem;

namespace flowcharts {

// The functions that call the open chart and the ones it calls, each a link to its chart.
class CallsPanel : public QWidget {
    Q_OBJECT
public:
    explicit CallsPanel(QWidget *parent = nullptr);
    void setLinks(const QVector<FunctionLink> &callers, const QVector<FunctionLink> &callees);
    // Replaces the lists with a note, for views that are not a function chart.
    void showMessage(const QString &message);
    // Lists the calls of the selected flowchart node above the chart's links; a node without
    // calls, and a new chart or message, removes the list.
    void setNode(const NodeDetails &details);
signals:
    void chartActivated(int document, const QString &qualname);

private:
    void addGroup(const QString &title, const QVector<FunctionLink> &links);

    QLabel *m_message;
    QTreeWidget *m_tree;
    QTreeWidgetItem *m_node = nullptr; // the selected node's group, owned by m_tree
};

} // namespace flowcharts

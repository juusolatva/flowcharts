#pragma once

#include "workspace.h"

#include <QList>
#include <QPersistentModelIndex>
#include <QSet>
#include <QWidget>

class QLineEdit;
class QEvent;
class QModelIndex;
class QTreeView;
class QStandardItem;
class QStandardItemModel;
class QSortFilterProxyModel;

namespace flowcharts {

class ChartBrowser : public QWidget {
    Q_OBJECT
public:
    explicit ChartBrowser(QWidget *parent = nullptr);
    void setWorkspace(const Workspace &workspace);
    void selectChart(const ChartRef &ref);
    void selectFile(const FileRef &ref);
    void focusSearch();
signals:
    void chartSelected(int document, const QString &qualname);
    void fileSelected(const QString &source, const QString &qualname);

protected:
    // Up, Down and Escape in the search box.
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    // Emits the navigation a chart or file row stands for.
    void open(const QModelIndex &index);
    // The visible chart and skipped-function rows, depth first: what a search goes through.
    QList<QModelIndex> matches() const;
    // The search highlight is the tree's selection, apart from its current row (the chart
    // shown), so moving it never navigates.
    QModelIndex highlighted() const;
    void highlight(const QModelIndex &index);
    // Highlights the first match while searching, else the chart shown.
    void showHighlight();
    void moveHighlight(int delta);
    void openHighlighted();
    // Programmatic selection updates the view (repaint, scroll) without emitting navigation.
    void setCurrent(const QModelIndex &index);
    // Whether every parent of index is expanded.
    bool revealed(const QModelIndex &index) const;
    // Every item of the tree, depth first.
    QList<QStandardItem *> items() const;
    // Whether the search box holds a search (not only blanks).
    bool searching() const;
    // Expands every row while searching, else every row the user has not collapsed.
    void applyExpansion();
    void collapseRecorded(const QModelIndex &parent);
    void recordExpansion(const QModelIndex &index, bool expanded);

    QLineEdit *m_search;
    QTreeView *m_tree;
    QStandardItemModel *m_model;
    QSortFilterProxyModel *m_filter;
    QPersistentModelIndex m_shown; // The row of the chart or file shown, in m_model.
    QSet<QString> m_collapsed;     // ChartTreeRole::Expansion of the rows the user collapsed.
    bool m_syncing = false;
    bool m_restoring = false;
};

} // namespace flowcharts

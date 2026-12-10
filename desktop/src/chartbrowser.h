#pragma once

#include "workspace.h"

#include <QList>
#include <QSet>
#include <QWidget>

class QLineEdit;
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

private:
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
    QSet<QString> m_collapsed; // ChartTreeRole::Expansion of the rows the user collapsed.
    bool m_syncing = false;
    bool m_restoring = false;
};

} // namespace flowcharts

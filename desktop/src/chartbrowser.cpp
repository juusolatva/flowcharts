#include "chartbrowser.h"

#include "charttree.h"

#include <QLineEdit>
#include <QScopedValueRollback>
#include <QSortFilterProxyModel>
#include <QStandardItemModel>
#include <QTreeView>
#include <QVBoxLayout>

namespace flowcharts {

ChartBrowser::ChartBrowser(QWidget *parent)
    : QWidget(parent), m_search(new QLineEdit(this)), m_tree(new QTreeView(this)),
      m_model(new QStandardItemModel(this)), m_filter(new QSortFilterProxyModel(this)) {
    auto *layout = new QVBoxLayout(this);
    layout->setContentsMargins(6, 6, 6, 6);
    m_search->setPlaceholderText("Search functions or files…");
    m_search->setClearButtonEnabled(true);
    m_search->setAccessibleName("Search charts");
    layout->addWidget(m_search);
    layout->addWidget(m_tree);
    m_filter->setSourceModel(m_model);
    m_filter->setFilterRole(ChartTreeRole::Search);
    m_filter->setFilterCaseSensitivity(Qt::CaseInsensitive);
    m_filter->setRecursiveFilteringEnabled(true);
    m_filter->setAutoAcceptChildRows(true);
    m_tree->setModel(m_filter);
    m_tree->setHeaderHidden(true);
    m_tree->setUniformRowHeights(true);
    m_tree->setAccessibleName("Files and charts");
    connect(m_search, &QLineEdit::textChanged, this, [this](const QString &text) {
        const QPersistentModelIndex current(m_tree->currentIndex());
        const QScopedValueRollback syncing(m_syncing, true);
        m_filter->setFilterFixedString(text);
        // Filtering can choose a neighbouring row; that is not user navigation.
        if (!current.isValid())
            m_tree->setCurrentIndex({});
        applyExpansion();
    });
    connect(m_tree, &QTreeView::collapsed, this,
            [this](const QModelIndex &index) { recordExpansion(index, false); });
    connect(m_tree, &QTreeView::expanded, this,
            [this](const QModelIndex &index) { recordExpansion(index, true); });
    connect(m_tree->selectionModel(), &QItemSelectionModel::currentChanged, this,
            [this](const QModelIndex &index) {
                if (m_syncing || !index.isValid())
                    return;
                if (index.data(ChartTreeRole::Qualname).isValid())
                    emit chartSelected(index.data(ChartTreeRole::Document).toInt(),
                                       index.data(ChartTreeRole::Qualname).toString());
                else if (index.data(ChartTreeRole::Source).isValid())
                    emit fileSelected(index.data(ChartTreeRole::Source).toString(),
                                      index.data(ChartTreeRole::Skipped).toString());
            });
}

void ChartBrowser::recordExpansion(const QModelIndex &index, bool expanded) {
    // Only the user's own choices count, not the rows a search or a refresh opens.
    if (m_restoring || !m_search->text().isEmpty())
        return;
    const auto key = index.data(ChartTreeRole::Expansion).toString();
    if (key.isEmpty())
        return;
    if (expanded)
        m_collapsed.remove(key);
    else
        m_collapsed.insert(key);
}

void ChartBrowser::applyExpansion() {
    const QScopedValueRollback restoring(m_restoring, true);
    m_tree->expandAll();
    if (!m_search->text().isEmpty())
        return;
    std::function<void(const QModelIndex &)> visit = [&](const QModelIndex &parent) {
        for (int row = 0; row < m_filter->rowCount(parent); ++row) {
            const auto index = m_filter->index(row, 0, parent);
            if (m_collapsed.contains(index.data(ChartTreeRole::Expansion).toString()))
                m_tree->collapse(index);
            visit(index);
        }
    };
    visit({});
}

bool ChartBrowser::revealed(const QModelIndex &index) const {
    for (auto parent = index.parent(); parent.isValid(); parent = parent.parent()) {
        if (!m_tree->isExpanded(parent))
            return false;
    }
    return true;
}

void ChartBrowser::setCurrent(const QModelIndex &index) {
    const QScopedValueRollback syncing(m_syncing, true);
    // Scrolling to a row expands its collapsed parents, and a new current row is scrolled to
    // while autoScroll is on. A row the user collapsed stays collapsed, even with the open
    // chart inside it, as in the browser.
    m_tree->setAutoScroll(false);
    m_tree->setCurrentIndex(index);
    m_tree->setAutoScroll(true);
    if (index.isValid() && revealed(index))
        m_tree->scrollTo(index);
}

QStandardItem *ChartBrowser::find(const std::function<bool(const QStandardItem &)> &matches) const {
    std::function<QStandardItem *(QStandardItem *)> visit = [&](QStandardItem *parent) {
        for (int row = 0; row < parent->rowCount(); ++row) {
            auto *item = parent->child(row);
            if (matches(*item))
                return item;
            if (auto *found = visit(item))
                return found;
        }
        return static_cast<QStandardItem *>(nullptr);
    };
    return visit(m_model->invisibleRootItem());
}

void ChartBrowser::setWorkspace(const Workspace &workspace) {
    const QScopedValueRollback syncing(m_syncing, true);
    buildChartTree(*m_model, workspace.entries(), *style(), palette());
    // Forget rows that left the workspace, so they do not collapse a namesake later.
    QSet<QString> present;
    find([&present](const QStandardItem &item) {
        present.insert(item.data(ChartTreeRole::Expansion).toString());
        return false;
    });
    m_collapsed.intersect(present);
    applyExpansion();
}

void ChartBrowser::selectChart(const ChartRef &ref) {
    const auto *item = find([&ref](const QStandardItem &candidate) {
        return candidate.data(ChartTreeRole::Qualname).isValid() &&
               candidate.data(ChartTreeRole::Document).toInt() == ref.document &&
               candidate.data(ChartTreeRole::Qualname).toString() == ref.qualname;
    });
    if (item) {
        setCurrent(m_filter->mapFromSource(item->index()));
        return;
    }
    const QScopedValueRollback syncing(m_syncing, true);
    m_tree->clearSelection();
}

void ChartBrowser::selectFile(const FileRef &ref) {
    const auto *file = find([&ref](const QStandardItem &candidate) {
        return candidate.data(ChartTreeRole::Expansion).toString() == "file\n" + ref.source;
    });
    if (!file) {
        setCurrent({});
        return;
    }
    const QStandardItem *selected = nullptr;
    for (int row = 0; row < file->rowCount() && !ref.qualname.isEmpty() && !selected; ++row) {
        if (file->child(row)->data(ChartTreeRole::Skipped).toString() == ref.qualname)
            selected = file->child(row);
    }
    setCurrent(m_filter->mapFromSource((selected ? selected : file)->index()));
}

void ChartBrowser::focusSearch() {
    m_search->setFocus();
    m_search->selectAll();
}

} // namespace flowcharts

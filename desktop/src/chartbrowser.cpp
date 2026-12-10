#include "chartbrowser.h"

#include "charttree.h"

#include <QKeyEvent>
#include <QLineEdit>
#include <QScopedValueRollback>
#include <QSortFilterProxyModel>
#include <QStandardItemModel>
#include <QTreeView>
#include <QVBoxLayout>

#include <algorithm>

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
        const QScopedValueRollback syncing(m_syncing, true);
        m_filter->setFilterFixedString(text.trimmed());
        applyExpansion();
        // Filtering can choose a neighbouring row; the current row stays the one shown, when
        // the search lets it be seen.
        setCurrent(m_filter->mapFromSource(m_shown));
    });
    m_search->installEventFilter(this);
    connect(m_search, &QLineEdit::returnPressed, this, &ChartBrowser::openHighlighted);
    connect(m_tree, &QTreeView::collapsed, this,
            [this](const QModelIndex &index) { recordExpansion(index, false); });
    connect(m_tree, &QTreeView::expanded, this,
            [this](const QModelIndex &index) { recordExpansion(index, true); });
    connect(m_tree->selectionModel(), &QItemSelectionModel::currentChanged, this,
            [this](const QModelIndex &index) {
                if (m_syncing || !index.isValid())
                    return;
                m_shown = m_filter->mapToSource(index);
                open(index);
            });
}

void ChartBrowser::open(const QModelIndex &index) {
    if (index.data(ChartTreeRole::Qualname).isValid())
        emit chartSelected(index.data(ChartTreeRole::Document).toInt(),
                           index.data(ChartTreeRole::Qualname).toString());
    else if (index.data(ChartTreeRole::Source).isValid())
        emit fileSelected(index.data(ChartTreeRole::Source).toString(),
                          index.data(ChartTreeRole::Skipped).toString());
}

bool ChartBrowser::eventFilter(QObject *watched, QEvent *event) {
    if (watched != m_search || event->type() != QEvent::KeyPress)
        return QWidget::eventFilter(watched, event);
    switch (static_cast<const QKeyEvent *>(event)->key()) {
    case Qt::Key_Down:
        moveHighlight(1);
        return searching();
    case Qt::Key_Up:
        moveHighlight(-1);
        return searching();
    case Qt::Key_Escape:
        if (m_search->text().isEmpty())
            return false; // nothing to end: the key goes on to the window
        m_search->clear();
        return true;
    default:
        return false;
    }
}

namespace {

// A chart or skipped-function row whose own search text has the query. Rows shown only
// because their file's path matches (the absolute source) are no match.
bool isMatch(const QModelIndex &index, const QString &query) {
    const bool chart = index.data(ChartTreeRole::Qualname).isValid() ||
                       !index.data(ChartTreeRole::Skipped).toString().isEmpty();
    return chart &&
           index.data(ChartTreeRole::Search).toString().contains(query, Qt::CaseInsensitive);
}

void collectMatches(const QAbstractItemModel &model, const QModelIndex &parent,
                    const QString &query, QList<QModelIndex> &result) {
    for (int row = 0; row < model.rowCount(parent); ++row) {
        const auto index = model.index(row, 0, parent);
        if (isMatch(index, query))
            result.append(index);
        collectMatches(model, index, query, result);
    }
}

} // namespace

QList<QModelIndex> ChartBrowser::matches() const {
    QList<QModelIndex> result;
    collectMatches(*m_filter, {}, m_search->text().trimmed(), result);
    return result;
}

QModelIndex ChartBrowser::highlighted() const {
    return m_tree->selectionModel()->selectedIndexes().value(0);
}

void ChartBrowser::highlight(const QModelIndex &index) {
    if (!index.isValid()) {
        m_tree->clearSelection();
        return;
    }
    m_tree->selectionModel()->select(index, QItemSelectionModel::ClearAndSelect |
                                                QItemSelectionModel::Rows);
    if (revealed(index))
        m_tree->scrollTo(index);
}

void ChartBrowser::showHighlight() {
    highlight(searching() ? matches().value(0) : m_tree->currentIndex());
}

void ChartBrowser::moveHighlight(int delta) {
    const auto all = matches();
    if (!searching() || all.isEmpty())
        return;
    const auto at = static_cast<int>(all.indexOf(highlighted()));
    highlight(all[std::clamp(at + delta, 0, static_cast<int>(all.size()) - 1)]);
}

void ChartBrowser::openHighlighted() {
    const QPersistentModelIndex index(highlighted());
    if (!searching() || !index.isValid())
        return;
    open(index);
    m_search->clear();
}

bool ChartBrowser::searching() const {
    return !m_search->text().trimmed().isEmpty();
}

void ChartBrowser::recordExpansion(const QModelIndex &index, bool expanded) {
    // Only the user's own choices count, not the rows a search or a refresh opens.
    if (m_restoring || searching())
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
    if (!searching())
        collapseRecorded({});
}

void ChartBrowser::collapseRecorded(const QModelIndex &parent) {
    for (int row = 0; row < m_filter->rowCount(parent); ++row) {
        const auto index = m_filter->index(row, 0, parent);
        if (m_collapsed.contains(index.data(ChartTreeRole::Expansion).toString()))
            m_tree->collapse(index);
        collapseRecorded(index);
    }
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
    showHighlight();
}

namespace {

void collectItems(const QStandardItem &parent, QList<QStandardItem *> &items) {
    for (int row = 0; row < parent.rowCount(); ++row) {
        auto *item = parent.child(row);
        items.append(item);
        collectItems(*item, items);
    }
}

} // namespace

QList<QStandardItem *> ChartBrowser::items() const {
    QList<QStandardItem *> result;
    collectItems(*m_model->invisibleRootItem(), result);
    return result;
}

void ChartBrowser::setWorkspace(const Workspace &workspace) {
    const QScopedValueRollback syncing(m_syncing, true);
    buildChartTree(*m_model, workspace.entries(), *style(), palette());
    // Forget rows that left the workspace, so they do not collapse a namesake later.
    QSet<QString> present;
    for (const auto *item : items())
        present.insert(item->data(ChartTreeRole::Expansion).toString());
    m_collapsed.intersect(present);
    applyExpansion();
}

void ChartBrowser::selectChart(const ChartRef &ref) {
    const auto all = items();
    const auto isChart = [&ref](const QStandardItem *item) {
        return item->data(ChartTreeRole::Qualname).isValid() &&
               item->data(ChartTreeRole::Document).toInt() == ref.document &&
               item->data(ChartTreeRole::Qualname).toString() == ref.qualname;
    };
    if (const auto found = std::find_if(all.cbegin(), all.cend(), isChart); found != all.cend()) {
        m_shown = (*found)->index();
        setCurrent(m_filter->mapFromSource(m_shown));
        return;
    }
    m_shown = QPersistentModelIndex();
    const QScopedValueRollback syncing(m_syncing, true);
    m_tree->clearSelection();
}

void ChartBrowser::selectFile(const FileRef &ref) {
    const auto all = items();
    // File rows are the ones with both a source and an expansion key.
    const auto isFile = [&ref](const QStandardItem *item) {
        return item->data(ChartTreeRole::Expansion).isValid() &&
               item->data(ChartTreeRole::Source).toString() == ref.source;
    };
    const auto found = std::find_if(all.cbegin(), all.cend(), isFile);
    if (found == all.cend()) {
        m_shown = QPersistentModelIndex();
        setCurrent({});
        return;
    }
    const QStandardItem *file = *found;
    const QStandardItem *selected = nullptr;
    for (int row = 0; row < file->rowCount() && !ref.qualname.isEmpty() && !selected; ++row) {
        if (file->child(row)->data(ChartTreeRole::Skipped).toString() == ref.qualname)
            selected = file->child(row);
    }
    m_shown = (selected ? selected : file)->index();
    setCurrent(m_filter->mapFromSource(m_shown));
}

void ChartBrowser::focusSearch() {
    m_search->setFocus();
    m_search->selectAll();
}

} // namespace flowcharts

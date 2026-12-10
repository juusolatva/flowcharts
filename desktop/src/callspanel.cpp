#include "callspanel.h"

#include <QLabel>
#include <QTreeWidget>
#include <QVBoxLayout>

#include <memory>

namespace flowcharts {
namespace {
constexpr int DocumentRole = Qt::UserRole + 1;
constexpr int QualnameRole = Qt::UserRole + 2;

// An entry that only informs: shown greyed out, never activated.
std::unique_ptr<QTreeWidgetItem> note(const QString &text) {
    auto result = std::make_unique<QTreeWidgetItem>(QStringList{text});
    result->setFlags(Qt::NoItemFlags);
    return result;
}
} // namespace

CallsPanel::CallsPanel(QWidget *parent)
    : QWidget(parent), m_message(new QLabel(this)), m_tree(new QTreeWidget(this)) {
    auto *layout = new QVBoxLayout(this);
    layout->setContentsMargins(6, 6, 6, 6);
    // Labels come from source code: never let QLabel guess they are rich text.
    m_message->setTextFormat(Qt::PlainText);
    m_message->setWordWrap(true);
    m_message->setAlignment(Qt::AlignTop | Qt::AlignLeft);
    layout->addWidget(m_message);
    layout->addWidget(m_tree);
    m_tree->setHeaderHidden(true);
    m_tree->setUniformRowHeights(true);
    m_tree->setAccessibleName("Callers and callees");
    // Activation (Enter or double-click), not the current item: opening a chart rebuilds
    // these lists, so moving through them with the arrow keys must not navigate.
    connect(m_tree, &QTreeWidget::itemActivated, this, [this](const QTreeWidgetItem *item) {
        if (item->data(0, QualnameRole).isValid())
            emit chartActivated(item->data(0, DocumentRole).toInt(),
                                item->data(0, QualnameRole).toString());
    });
    showMessage({});
}

void CallsPanel::addGroup(const QString &title, const QVector<FunctionLink> &links) {
    auto *group = new QTreeWidgetItem(m_tree, {QString("%1 (%2)").arg(title).arg(links.size())});
    group->setFlags(Qt::ItemIsEnabled);
    // addChild() takes ownership of each item.
    for (const auto &link : links) {
        auto item = std::make_unique<QTreeWidgetItem>(QStringList{link.label});
        item->setData(0, DocumentRole, link.chart.document);
        item->setData(0, QualnameRole, link.chart.qualname);
        group->addChild(item.release());
    }
    if (links.isEmpty())
        group->addChild(note("None").release());
    group->setExpanded(true);
}

void CallsPanel::setNode(const NodeDetails &details) {
    if (m_node) {
        // Taken out of the tree, the group is ours to delete.
        const std::unique_ptr<QTreeWidgetItem> removed(
            m_tree->takeTopLevelItem(m_tree->indexOfTopLevelItem(m_node)));
        m_node = nullptr;
    }
    const auto count = details.calls.size() + details.unlinked.size();
    if (count == 0)
        return;
    auto group =
        std::make_unique<QTreeWidgetItem>(QStringList{QString("This node calls (%1)").arg(count)});
    group->setFlags(Qt::ItemIsEnabled);
    m_node = group.get();
    m_tree->insertTopLevelItem(0, group.release());
    for (const auto &call : details.calls) {
        const auto text = QStringLiteral(u"→ ") + call.label;
        if (!call.chart) {
            m_node->addChild(note(text).release());
            continue;
        }
        auto item = std::make_unique<QTreeWidgetItem>(QStringList{text});
        item->setData(0, DocumentRole, call.chart->document);
        item->setData(0, QualnameRole, call.chart->qualname);
        m_node->addChild(item.release());
    }
    for (const auto &text : details.unlinked)
        m_node->addChild(note(text).release());
    m_node->setExpanded(true);
}

void CallsPanel::setLinks(const QVector<FunctionLink> &callers,
                          const QVector<FunctionLink> &callees) {
    m_tree->clear();
    m_node = nullptr;
    addGroup("Called by", callers);
    addGroup("Calls", callees);
    m_message->hide();
    m_tree->show();
}

void CallsPanel::showMessage(const QString &message) {
    m_tree->clear();
    m_node = nullptr;
    m_tree->hide();
    m_message->setText(message);
    m_message->show();
}

} // namespace flowcharts

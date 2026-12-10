#pragma once

// Workspaces and tree helpers shared by the chart browser tests.
#include "workspace.h"

#include <QAbstractItemModel>
#include <QJsonArray>
#include <QTextDocument>
#include <QTreeView>

namespace flowcharts::testing {

// A workspace whose documents are only placeholders: the chart browser reads the entries.
inline Workspace browserWorkspace(const QJsonArray &entries) {
    QJsonArray documents;
    for ([[maybe_unused]] const auto &entry : entries)
        documents.append(QJsonObject{{"source_text", ""},
                                     {"document", QJsonObject{{"schema_version", 3},
                                                              {"source", "/x.py"},
                                                              {"functions", QJsonArray{}}}}});
    Workspace workspace;
    if (QString error; !workspace.setSnapshot(
            {{"generation", 1}, {"entries", entries}, {"documents", documents}}, error))
        qFatal("%s", qPrintable(error));
    return workspace;
}

inline QJsonObject browserEntry(const QString &key, const QString &source, int doc,
                                const QJsonArray &functions = {}) {
    return {{"key", key}, {"source", source}, {"doc", doc}, {"functions", functions}};
}

// The labels under parent in the browser's tree, in display order.
inline QStringList labels(const QAbstractItemModel *model, const QModelIndex &parent = {}) {
    QStringList result;
    for (int row = 0; row < model->rowCount(parent); ++row)
        result.append(model->index(row, 0, parent).data().toString());
    return result;
}

inline QModelIndex child(const QAbstractItemModel *model, const QModelIndex &parent,
                         const QString &label) {
    for (int row = 0; row < model->rowCount(parent); ++row) {
        if (model->index(row, 0, parent).data().toString() == label)
            return model->index(row, 0, parent);
    }
    return {};
}

// A tooltip as the tree shows plain text: escaped, so Qt never reads it as markup.
inline QString plain(const QString &text) {
    return Qt::convertFromPlainText(text, Qt::WhiteSpaceNoWrap);
}

// pkg/a.py has f, g and the skipped h; b.py has f.
inline Workspace searchWorkspace() {
    auto a = browserEntry(
        "pkg/a", "/p/pkg/a.py", 0,
        {QJsonObject{{"qualname", "f"}, {"line", 1}}, QJsonObject{{"qualname", "g"}, {"line", 5}}});
    a["skipped"] =
        QJsonArray{QJsonObject{{"qualname", "h"}, {"line", 9}, {"message", "bad syntax"}}};
    return browserWorkspace(
        {a, browserEntry("b", "/p/b.py", 1, {QJsonObject{{"qualname", "f"}, {"line", 1}}})});
}

// The highlighted row as "file/chart", or "" when nothing is highlighted.
inline QString highlighted(const QTreeView &tree) {
    const auto rows = tree.selectionModel()->selectedIndexes();
    if (rows.isEmpty())
        return {};
    return rows[0].parent().data().toString() + '/' + rows[0].data().toString();
}

} // namespace flowcharts::testing

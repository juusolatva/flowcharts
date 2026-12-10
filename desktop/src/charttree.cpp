#include "charttree.h"

#include <QJsonObject>
#include <QPalette>
#include <QStandardItemModel>
#include <QStyle>
#include <QTextDocument>

#include <algorithm>
#include <memory>
#include <vector>

namespace flowcharts {
namespace {

struct Folder {
    QString name;
    QString path;
    std::vector<std::unique_ptr<Folder>> folders;
    std::vector<QJsonObject> files;

    Folder &child(const QString &childName) {
        for (const auto &folder : folders) {
            if (folder->name == childName)
                return *folder;
        }
        auto folder = std::make_unique<Folder>();
        folder->name = childName;
        folder->path = path.isEmpty() ? childName : path + '/' + childName;
        folders.push_back(std::move(folder));
        return *folders.back();
    }
};

struct Chart {
    QString qualname;
    int line = 0;
    QString skipped; // Why the function was skipped; empty for a charted function.
    bool isSkipped = false;
};

QString baseName(const QString &source) {
    return source.mid(std::max(source.lastIndexOf('/'), source.lastIndexOf('\\')) + 1);
}

// Tooltips show source paths and messages: escape them, so Qt never reads them as markup.
void setPlainToolTip(QStandardItem &target, const QString &text) {
    target.setToolTip(Qt::convertFromPlainText(text, Qt::WhiteSpaceNoWrap));
}

std::unique_ptr<QStandardItem> item(const QString &label) {
    auto result = std::make_unique<QStandardItem>(label);
    result->setEditable(false);
    return result;
}

std::vector<Chart> charts(const QJsonObject &entry) {
    std::vector<Chart> result;
    for (const auto &value : entry["functions"].toArray()) {
        const auto function = value.toObject();
        result.push_back({function["qualname"].toString(), function["line"].toInt(), {}, false});
    }
    for (const auto &value : entry["skipped"].toArray()) {
        const auto skipped = value.toObject();
        result.push_back({skipped["qualname"].toString(), skipped["line"].toInt(),
                          skipped["message"].toString(), true});
    }
    std::stable_sort(result.begin(), result.end(),
                     [](const Chart &a, const Chart &b) { return a.line < b.line; });
    if (entry["has_module"].toBool())
        result.push_back({"<module>", 0, {}, false});
    return result;
}

std::unique_ptr<QStandardItem> chartItem(const QJsonObject &entry, const Chart &chart,
                                         const QStyle &style) {
    const auto key = entry["key"].toString();
    const auto source = entry["source"].toString();
    auto result = item(chart.isSkipped ? chart.qualname + " (skipped)" : chart.qualname);
    result->setData(key + ' ' + chart.qualname, ChartTreeRole::Search);
    if (chart.isSkipped) {
        result->setIcon(style.standardIcon(QStyle::SP_MessageBoxWarning));
        setPlainToolTip(*result, chart.skipped);
        result->setData(source, ChartTreeRole::Source);
        result->setData(chart.qualname, ChartTreeRole::Skipped);
    } else {
        result->setData(entry["doc"].isDouble() ? entry["doc"].toInt() : -1,
                        ChartTreeRole::Document);
        result->setData(chart.qualname, ChartTreeRole::Qualname);
    }
    return result;
}

std::unique_ptr<QStandardItem> fileItem(const QJsonObject &entry, const QStyle &style,
                                        const QPalette &palette) {
    const auto source = entry["source"].toString();
    auto result = item(baseName(source));
    const bool failed = entry["error"].isString();
    result->setIcon(
        style.standardIcon(failed ? QStyle::SP_MessageBoxWarning : QStyle::SP_FileIcon));
    setPlainToolTip(*result, failed ? source + '\n' + entry["error"].toString() : source);
    if (entry["empty"].toBool())
        result->setForeground(palette.color(QPalette::Disabled, QPalette::Text));
    result->setData(source, ChartTreeRole::Source);
    result->setData(entry["key"].toString() + ' ' + source, ChartTreeRole::Search);
    result->setData("file\n" + entry["key"].toString(), ChartTreeRole::Expansion);
    for (const auto &chart : charts(entry))
        result->appendRow(chartItem(entry, chart, style).release());
    return result;
}

void appendFolder(QStandardItem &parent, const Folder &folder, const QStyle &style,
                  const QPalette &palette) {
    for (const auto &child : folder.folders) {
        auto row = item(child->name);
        row->setIcon(style.standardIcon(QStyle::SP_DirIcon));
        setPlainToolTip(*row, child->path);
        row->setData(child->path, ChartTreeRole::Search);
        row->setData("folder\n" + child->path, ChartTreeRole::Expansion);
        appendFolder(*row, *child, style, palette);
        parent.appendRow(row.release());
    }
    for (const auto &entry : folder.files)
        parent.appendRow(fileItem(entry, style, palette).release());
}

} // namespace

void buildChartTree(QStandardItemModel &model, const QJsonArray &entries, const QStyle &style,
                    const QPalette &palette) {
    model.clear();
    auto calls = item("Call graph");
    calls->setIcon(style.standardIcon(QStyle::SP_ComputerIcon));
    calls->setData(-1, ChartTreeRole::Document);
    calls->setData(QString(), ChartTreeRole::Qualname);
    calls->setData("call graph Call graph", ChartTreeRole::Search);
    model.appendRow(calls.release());
    Folder root;
    for (const auto &value : entries) {
        const auto entry = value.toObject();
        const auto segments = entry["key"].toString().split('/');
        Folder *folder = &root;
        for (qsizetype i = 0; i + 1 < segments.size(); ++i)
            folder = &folder->child(segments[i]);
        folder->files.push_back(entry);
    }
    appendFolder(*model.invisibleRootItem(), root, style, palette);
}

} // namespace flowcharts

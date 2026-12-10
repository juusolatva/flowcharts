#pragma once

#include <QJsonArray>
#include <Qt>

class QPalette;
class QStandardItemModel;
class QStyle;

namespace flowcharts {

// Item data roles of the chart tree.
namespace ChartTreeRole {
constexpr int Document = Qt::UserRole + 1;
constexpr int Qualname = Qt::UserRole + 2;
constexpr int Search = Qt::UserRole + 3;
constexpr int Source = Qt::UserRole + 4;
constexpr int Skipped = Qt::UserRole + 5;
// Names a folder or file (by its output key) across snapshots, to keep it collapsed.
constexpr int Expansion = Qt::UserRole + 6;
} // namespace ChartTreeRole

// Replaces model's rows with the call graph and the snapshot entries' charts: folders from the
// output keys (folders before files, in entry order), each file named after its source file,
// its functions and skipped functions by line, and its module chart last.
void buildChartTree(QStandardItemModel &model, const QJsonArray &entries, const QStyle &style,
                    const QPalette &palette);

} // namespace flowcharts

#pragma once

#include "callindex.h"

#include <QJsonArray>
#include <QJsonObject>
#include <QSet>
#include <optional>

namespace flowcharts {

struct FileRef {
    QString source;
    QString qualname; // Empty for a file; otherwise the selected skipped function.
};

// What a view shows in place of a chart that left the workspace.
inline constexpr char ChartGoneMessage[] =
    "This chart no longer exists. Choose another chart in the list, or open the call graph.";

struct FileView {
    int document = -1;
    QString message;
    int line = 0;
};

// A chart a node's call is linked to; chart is set when exactly one chart is that target.
struct NodeCall {
    QString label; // "module.qualname", or the qualname alone without a module
    std::optional<ChartRef> chart;
};

struct NodeDetails {
    QString lines;           // "line N", "lines N–M", or empty for nodes without a location
    QVector<NodeCall> calls; // distinct linked targets, in call order
    QStringList unlinked;    // the text of the calls linked to nothing
};

// Semantic data only. Geometry, widget state and subprocess management live elsewhere.
class Workspace {
public:
    bool setSnapshot(const QJsonObject &snapshot, QString &error);
    int generation() const { return m_snapshot["generation"].toInt(); }
    QJsonArray entries() const { return m_snapshot["entries"].toArray(); }
    QStringList diagnostics() const;
    QString sourceText(int document) const;
    QString sourcePath(int document) const;
    // The view of a file, or of one of its charts that cannot be drawn: the file's error, else
    // the function's skipped message, else ChartGoneMessage when the file has no such chart
    // (an empty message: it has). Nothing for a file outside the workspace without a qualname.
    std::optional<FileView> fileView(const FileRef &ref) const;
    QString key(const ChartRef &ref) const;
    QJsonObject chart(const ChartRef &ref) const;
    QJsonObject node(const ChartRef &ref, const QString &id) const;
    // One line naming a node: a flowchart node's label, or a call-graph node's function.
    QString nodeTitle(const ChartRef &ref, const QString &id) const;
    QString nodeForLine(const ChartRef &ref, int line) const;
    // The chart a source line of a document belongs to: the smallest function around it
    // (earliest on ties), else the module chart when the file has one.
    std::optional<ChartRef> chartForLine(int document, int line) const;
    std::optional<ChartRef> findChart(const QString &source, const QString &qualname) const;
    std::optional<ChartRef> target(const ChartRef &ref, const QString &node) const;
    // What a flowchart node spans and calls; empty for the call graph and unknown nodes.
    NodeDetails nodeDetails(const ChartRef &ref, const QString &id) const;
    // The flowchart nodes with a linked call; none for the call graph.
    QSet<QString> nodesWithCalls(const ChartRef &ref) const;
    // A node's lines and, when double-click opens a chart, which one.
    QString nodeTooltip(const ChartRef &ref, const QString &id) const;
    // The charts with a linked call to ref, and the function charts ref calls, in the
    // engine's edge order. Empty for the call graph and for charts no edge names.
    QVector<FunctionLink> callers(const ChartRef &ref) const { return m_calls.callers(ref); }
    QVector<FunctionLink> callees(const ChartRef &ref) const { return m_calls.callees(ref); }

private:
    QJsonObject document(int index) const;
    std::optional<ChartRef> callGraphTarget(const QString &id) const;
    // Adds the chart a linked call target names; false if it differs from one found earlier.
    // The calls written in a node of a flowchart, in order.
    QVector<QJsonObject> nodeCalls(const ChartRef &ref, const QString &id) const;
    bool addCallTarget(const QJsonObject &target, std::optional<ChartRef> &result) const;
    // Adds a call to the details, unless its target is listed already.
    void addNodeCall(const QJsonObject &call, QStringList &seen, NodeDetails &details) const;
    QJsonObject m_snapshot;
    CallIndex m_calls;
};

} // namespace flowcharts

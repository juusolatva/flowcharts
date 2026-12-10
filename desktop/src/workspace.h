#pragma once

#include <QJsonArray>
#include <QJsonObject>
#include <QVector>
#include <optional>

namespace flowcharts {

struct ChartRef {
    int document = -1; // -1 denotes the run's call graph
    QString qualname;
    ChartRef() = default;
    ChartRef(int doc, const QString &name) : document(doc), qualname(name) {}
    friend bool operator==(const ChartRef &a, const ChartRef &b) {
        return a.document == b.document && a.qualname == b.qualname;
    }
};

// A function chart another one calls or is called by, named for a list of links.
struct FunctionLink {
    ChartRef chart;
    QString label; // The qualname, followed by the file key when several files define it.
    friend bool operator==(const FunctionLink &a, const FunctionLink &b) {
        return a.chart == b.chart && a.label == b.label;
    }
};

struct FileRef {
    QString source;
    QString qualname; // Empty for a file; otherwise the selected skipped function.
};

struct FileView {
    int document = -1;
    QString message;
    int line = 0;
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
    std::optional<FileView> fileView(const FileRef &ref) const;
    QString key(const ChartRef &ref) const;
    QJsonObject chart(const ChartRef &ref) const;
    QJsonObject node(const ChartRef &ref, const QString &id) const;
    // One line naming a node: a flowchart node's label, or a call-graph node's function.
    QString nodeTitle(const ChartRef &ref, const QString &id) const;
    QString nodeForLine(const ChartRef &ref, int line) const;
    std::optional<ChartRef> findChart(const QString &source, const QString &qualname) const;
    std::optional<ChartRef> target(const ChartRef &ref, const QString &node) const;
    // The charts with a linked call to ref, and the function charts ref calls, in the
    // engine's edge order. Empty for the call graph and for charts no edge names.
    QVector<FunctionLink> callers(const ChartRef &ref) const;
    QVector<FunctionLink> callees(const ChartRef &ref) const;

private:
    QJsonObject document(int index) const;
    std::optional<ChartRef> callGraphTarget(const QString &id) const;
    // Adds the chart a linked call target names; false if it differs from one found earlier.
    bool addCallTarget(const QJsonObject &target, std::optional<ChartRef> &result) const;
    // The far end of every edge whose near end (caller or callee, by `fromCaller`) is ref.
    QVector<FunctionLink> links(const ChartRef &ref, bool fromCaller) const;
    QJsonObject m_snapshot;
};

} // namespace flowcharts

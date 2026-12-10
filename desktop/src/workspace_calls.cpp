// The calls of a workspace's charts and the charts they lead to.
#include "workspace.h"

namespace flowcharts {

std::optional<ChartRef> Workspace::callGraphTarget(const QString &id) const {
    // Call-graph node IDs are "{document index}#{qualname}".
    const int separator = id.indexOf('#');
    if (separator <= 0)
        return std::nullopt;
    bool ok = false;
    const int index = id.left(separator).toInt(&ok);
    // A negative index names no document, so its chart is empty.
    if (ChartRef result{index, id.mid(separator + 1)}; ok && !chart(result).isEmpty())
        return result;
    return std::nullopt;
}

bool Workspace::addCallTarget(const QJsonObject &target, std::optional<ChartRef> &result) const {
    const auto docs = m_snapshot["documents"].toArray();
    for (int i = 0; i < docs.size(); ++i) {
        const auto doc = document(i)["document"].toObject();
        ChartRef candidate{i, target["qualname"].toString()};
        if (doc["module_name"] != target["module"] || chart(candidate).isEmpty())
            continue;
        if (result && !(*result == candidate))
            return false;
        result = candidate;
    }
    return true;
}

QVector<QJsonObject> Workspace::nodeCalls(const ChartRef &ref, const QString &id) const {
    QVector<QJsonObject> result;
    for (const auto &value : chart(ref)["calls"].toArray()) {
        if (auto call = value.toObject(); call["node"].toString() == id)
            result.append(call);
    }
    return result;
}

std::optional<ChartRef> Workspace::target(const ChartRef &ref, const QString &id) const {
    if (ref.document < 0)
        return callGraphTarget(id);
    std::optional<ChartRef> result;
    for (const auto &call : nodeCalls(ref, id)) {
        if (call["target"].isObject() && !addCallTarget(call["target"].toObject(), result))
            return std::nullopt;
    }
    return result;
}

namespace {

QString lineLabel(const QJsonValue &location) {
    if (!location.isObject())
        return {};
    const int first = location["line"].toInt();
    const int last = location["end_line"].toInt();
    return first == last ? QString("line %1").arg(first)
                         : QStringLiteral(u"lines %1–%2").arg(first).arg(last);
}

QString targetLabel(const QJsonObject &target) {
    const auto moduleName = target["module"].toString();
    const auto qualname = target["qualname"].toString();
    return moduleName.isEmpty() ? qualname : moduleName + '.' + qualname;
}

} // namespace

void Workspace::addNodeCall(const QJsonObject &call, QStringList &seen,
                            NodeDetails &details) const {
    if (!call["target"].isObject()) {
        details.unlinked.append(call["text"].toString());
        return;
    }
    // The same target twice is listed once; "a.b"+"c" and "a"+"b.c" are different ones.
    const auto target = call["target"].toObject();
    const auto key = target["module"].toString() + '\n' + target["qualname"].toString();
    if (seen.contains(key))
        return;
    seen.append(key);
    std::optional<ChartRef> chart;
    if (!addCallTarget(target, chart))
        chart.reset(); // several charts are this target
    details.calls.append({targetLabel(target), chart});
}

NodeDetails Workspace::nodeDetails(const ChartRef &ref, const QString &id) const {
    NodeDetails result;
    if (ref.document < 0)
        return result;
    result.lines = lineLabel(node(ref, id)["location"]);
    QStringList seen; // the targets listed, as "module\nqualname"
    for (const auto &call : nodeCalls(ref, id))
        addNodeCall(call, seen, result);
    return result;
}

QSet<QString> Workspace::nodesWithCalls(const ChartRef &ref) const {
    QSet<QString> result;
    if (ref.document < 0)
        return result;
    for (const auto &value : chart(ref)["calls"].toArray()) {
        if (const auto call = value.toObject(); call["target"].isObject())
            result.insert(call["node"].toString());
    }
    return result;
}

QString Workspace::nodeTooltip(const ChartRef &ref, const QString &id) const {
    QStringList lines;
    if (ref.document >= 0)
        lines.append(lineLabel(node(ref, id)["location"]));
    if (const auto opens = target(ref, id))
        lines.append("Double-click to open " + opens->qualname);
    lines.removeAll(QString());
    return lines.join('\n');
}

} // namespace flowcharts

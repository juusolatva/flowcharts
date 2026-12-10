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
    if (ChartRef result{index, id.mid(separator + 1)}; ok && index >= 0 && !chart(result).isEmpty())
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

std::optional<ChartRef> Workspace::target(const ChartRef &ref, const QString &id) const {
    if (ref.document < 0)
        return callGraphTarget(id);
    std::optional<ChartRef> result;
    for (const auto &value : chart(ref)["calls"].toArray()) {
        const auto call = value.toObject();
        if (call["node"].toString() != id || !call["target"].isObject())
            continue;
        if (!addCallTarget(call["target"].toObject(), result))
            return std::nullopt;
    }
    return result;
}

} // namespace flowcharts

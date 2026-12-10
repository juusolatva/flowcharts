#include "callindex.h"

#include <QJsonArray>
#include <QSet>

#include <limits>
#include <optional>

namespace flowcharts {
namespace {

// What the snapshot's entries say about its files and charts.
struct Files {
    QHash<int, QString> keys;         // Output key of each document index.
    QHash<QString, int> counts;       // How many files define each chart name.
    QSet<QPair<int, QString>> charts; // Every chart, "<module>" included.

    explicit Files(const QJsonArray &entries) {
        for (const auto &value : entries) {
            const auto entry = value.toObject();
            if (!entry["doc"].isDouble())
                continue;
            const int doc = entry["doc"].toInt();
            keys.insert(doc, entry["key"].toString());
            QSet<QString> names;
            for (const auto &function : entry["functions"].toArray())
                names.insert(function.toObject()["qualname"].toString());
            if (entry["has_module"].toBool())
                names.insert("<module>");
            for (const auto &name : names) {
                ++counts[name];
                charts.insert({doc, name});
            }
        }
    }

    // One end of an edge, `[document index, qualname]`, when it names a known chart.
    std::optional<ChartRef> chart(const QJsonValue &value) const {
        const auto end = value.toArray();
        if (end.size() != 2 || !end[1].isString())
            return std::nullopt;
        // toInteger() rejects fractions, so 0.5 cannot pass for document 0.
        const qint64 doc = end[0].toInteger(-1);
        if (doc < 0 || doc > std::numeric_limits<int>::max() ||
            !charts.contains({int(doc), end[1].toString()}))
            return std::nullopt;
        return ChartRef{int(doc), end[1].toString()};
    }

    FunctionLink link(const ChartRef &ref) const {
        if (counts.value(ref.qualname) < 2)
            return {ref, ref.qualname};
        return {ref, QString("%1 (%2)").arg(ref.qualname, keys.value(ref.document))};
    }
};

} // namespace

CallIndex::CallIndex(const QJsonObject &snapshot) {
    const Files files(snapshot["entries"].toArray());
    for (const auto &value : snapshot["edges"].toArray()) {
        const auto edge = value.toArray();
        if (edge.size() != 2)
            continue;
        const auto caller = files.chart(edge[0]);
        const auto callee = files.chart(edge[1]);
        if (!caller || !callee)
            continue;
        m_callees[{caller->document, caller->qualname}].append(files.link(*callee));
        m_callers[{callee->document, callee->qualname}].append(files.link(*caller));
    }
}

QVector<FunctionLink> CallIndex::callers(const ChartRef &ref) const {
    return m_callers.value({ref.document, ref.qualname});
}

QVector<FunctionLink> CallIndex::callees(const ChartRef &ref) const {
    return m_callees.value({ref.document, ref.qualname});
}

} // namespace flowcharts

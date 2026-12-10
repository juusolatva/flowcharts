#include "workspace.h"

#include <QHash>
#include <QSet>

#include <limits>

namespace flowcharts {
namespace {

// Why one entry of a snapshot's "documents" cannot be shown, or an empty string.
QString documentError(const QJsonObject &entry) {
    const auto doc = entry["document"].toObject();
    if (doc["schema_version"] != QJsonValue(3))
        return "Unsupported document schema; this GUI requires IR schema version 3";
    if (!entry["source_text"].isString() || !doc["source"].isString() ||
        !doc["functions"].isArray())
        return "Malformed document in workspace snapshot";
    return {};
}

} // namespace

bool Workspace::setSnapshot(const QJsonObject &snapshot, QString &error) {
    if (!snapshot["generation"].isDouble() || snapshot["generation"].toInt() < 1 ||
        !snapshot["entries"].isArray() || !snapshot["documents"].isArray()) {
        error = "Malformed workspace snapshot from engine";
        return false;
    }
    for (const auto &value : snapshot["documents"].toArray()) {
        if (const auto problem = documentError(value.toObject()); !problem.isEmpty()) {
            error = problem;
            return false;
        }
    }
    m_snapshot = snapshot;
    return true;
}

QJsonObject Workspace::document(int index) const {
    const auto docs = m_snapshot["documents"].toArray();
    return index < 0 || index >= docs.size() ? QJsonObject{} : docs[index].toObject();
}

QString Workspace::sourceText(int index) const {
    return document(index)["source_text"].toString();
}
QString Workspace::sourcePath(int index) const {
    return document(index)["document"].toObject()["source"].toString();
}

namespace {

// Fills in why the named function was skipped, when the file's skipped list names it.
void setSkipped(const QJsonArray &skipped, const QString &qualname, FileView &view) {
    for (const auto &value : skipped) {
        const auto entry = value.toObject();
        if (entry["qualname"].toString() == qualname) {
            view.message = entry["message"].toString();
            view.line = entry["line"].toInt();
            return;
        }
    }
}

} // namespace

std::optional<FileView> Workspace::fileView(const FileRef &ref) const {
    for (const auto &value : entries()) {
        const auto entry = value.toObject();
        if (entry["source"].toString() != ref.source)
            continue;
        FileView result;
        if (entry["doc"].isDouble())
            result.document = entry["doc"].toInt();
        result.message = entry["error"].toString();
        if (result.message.isEmpty() && !ref.qualname.isEmpty())
            setSkipped(entry["skipped"].toArray(), ref.qualname, result);
        return result;
    }
    return std::nullopt;
}

QString Workspace::key(const ChartRef &ref) const {
    return ref.document < 0 ? "<callgraph>" : sourcePath(ref.document) + '\n' + ref.qualname;
}

QJsonObject Workspace::chart(const ChartRef &ref) const {
    const auto doc = document(ref.document)["document"].toObject();
    if (ref.qualname == "<module>")
        return doc["module"].toObject();
    for (const auto &value : doc["functions"].toArray()) {
        if (value.toObject()["qualname"].toString() == ref.qualname)
            return value.toObject();
    }
    return {};
}

QJsonObject Workspace::node(const ChartRef &ref, const QString &id) const {
    for (const auto &value : chart(ref)["nodes"].toArray()) {
        if (value.toObject()["id"].toString() == id)
            return value.toObject();
    }
    return {};
}

QString Workspace::nodeTitle(const ChartRef &ref, const QString &id) const {
    if (ref.document >= 0)
        return node(ref, id)["label"].toString().section('\n', 0, 0);
    const auto function = target(ref, id);
    if (!function)
        return {};
    const QJsonObject doc = document(function->document)["document"].toObject();
    const QString module = doc.value("module_name").toString();
    // Without a module name (a top-level __init__.py), name the file, as the cluster does.
    const QString owner = module.isEmpty() ? doc.value("source").toString() : module;
    if (function->qualname == "<module>")
        return owner + " (module)";
    return owner + (module.isEmpty() ? ": " : ".") + function->qualname;
}

QString Workspace::nodeForLine(const ChartRef &ref, int line) const {
    QString best;
    int bestSpan = std::numeric_limits<int>::max();
    for (const auto &value : chart(ref)["nodes"].toArray()) {
        const auto n = value.toObject();
        if (!n["location"].isObject())
            continue;
        const auto loc = n["location"].toObject();
        const int first = loc["line"].toInt();
        const int last = loc["end_line"].toInt();
        if (first <= line && line <= last && last - first < bestSpan) {
            best = n["id"].toString();
            bestSpan = last - first;
        }
    }
    return best;
}

std::optional<ChartRef> Workspace::findChart(const QString &source, const QString &qualname) const {
    const auto docs = m_snapshot["documents"].toArray();
    for (int i = 0; i < docs.size(); ++i) {
        ChartRef ref{i, qualname};
        if (sourcePath(i) == source && !chart(ref).isEmpty())
            return ref;
    }
    return std::nullopt;
}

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

namespace {

// One end of a snapshot edge, `[document index, qualname]`; nullopt when malformed.
std::optional<ChartRef> edgeEnd(const QJsonValue &value) {
    const auto end = value.toArray();
    if (end.size() != 2 || !end[0].isDouble() || !end[1].isString())
        return std::nullopt;
    return ChartRef{end[0].toInt(), end[1].toString()};
}

// How many files define each chart name, counting a module chart as "<module>".
QHash<QString, int> qualnameCounts(const QJsonArray &entries) {
    QHash<QString, int> counts;
    for (const auto &value : entries) {
        const auto entry = value.toObject();
        QSet<QString> names;
        for (const auto &function : entry["functions"].toArray())
            names.insert(function.toObject()["qualname"].toString());
        if (entry["has_module"].toBool())
            names.insert("<module>");
        for (const auto &name : names)
            ++counts[name];
    }
    return counts;
}

} // namespace

QVector<FunctionLink> Workspace::links(const ChartRef &ref, bool fromCaller) const {
    if (ref.document < 0)
        return {};
    const auto all = entries();
    QHash<int, QString> keys;
    for (const auto &value : all) {
        const auto entry = value.toObject();
        if (entry["doc"].isDouble())
            keys.insert(entry["doc"].toInt(), entry["key"].toString());
    }
    const auto counts = qualnameCounts(all);
    QVector<FunctionLink> result;
    for (const auto &value : m_snapshot["edges"].toArray()) {
        const auto edge = value.toArray();
        if (edge.size() != 2)
            continue;
        const auto near = edgeEnd(edge[fromCaller ? 0 : 1]);
        const auto far = edgeEnd(edge[fromCaller ? 1 : 0]);
        if (!near || !far || !(*near == ref) || !keys.contains(far->document))
            continue;
        const auto label = counts.value(far->qualname) > 1
                               ? QString("%1 (%2)").arg(far->qualname, keys[far->document])
                               : far->qualname;
        result.append({*far, label});
    }
    return result;
}

QVector<FunctionLink> Workspace::callers(const ChartRef &ref) const {
    return links(ref, false);
}

QVector<FunctionLink> Workspace::callees(const ChartRef &ref) const {
    return links(ref, true);
}

QStringList Workspace::diagnostics() const {
    QStringList messages;
    for (const auto &message : m_snapshot["messages"].toArray())
        messages.append(message.toString());
    for (const auto &value : entries()) {
        const auto entry = value.toObject();
        if (entry["error"].isString() && !messages.contains(entry["error"].toString()))
            messages.append(entry["error"].toString());
        for (const auto &skipped : entry["skipped"].toArray()) {
            const auto warning = skipped.toObject();
            // One arg() call: chained ones would expand a "%2" in a file name.
            const int line = warning["line"].toInt();
            const QString where =
                line > 0 ? QString("%1:%2").arg(entry["source"].toString(), QString::number(line))
                         : entry["source"].toString();
            messages.append(
                QString("%1: %2: %3")
                    .arg(where, warning["qualname"].toString(), warning["message"].toString()));
        }
    }
    return messages;
}

} // namespace flowcharts

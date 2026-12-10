#include "workspace.h"

#include <QJsonArray>
#include <QtTest>

using namespace flowcharts;

namespace {

QJsonObject call(const QString &text, const QString &module = {}, const QString &qualname = {}) {
    QJsonObject result{{"node", "busy"}, {"text", text}};
    result["target"] = qualname.isEmpty()
                           ? QJsonValue()
                           : QJsonValue(QJsonObject{{"module", module}, {"qualname", qualname}});
    return result;
}

QJsonObject document(const QString &source, const QString &module, const QJsonArray &charts) {
    return {{"source_text", ""},
            {"document", QJsonObject{{"schema_version", 3},
                                     {"source", source},
                                     {"module_name", module},
                                     {"functions", charts}}}};
}

// a.f's node "busy" (lines 3-7) calls a.g twice, b.h (not in the run), c.k (two files are
// module c), m (no module) and print(x) (unlinked); "one" spans line 3 only.
Workspace detailsWorkspace() {
    const auto location = [](int first, int last) {
        return QJsonObject{{"line", first}, {"end_line", last}};
    };
    QJsonObject f{
        {"qualname", "f"},
        {"nodes", QJsonArray{QJsonObject{{"id", "start"}, {"location", QJsonValue::Null}},
                             QJsonObject{{"id", "one"}, {"location", location(3, 3)}},
                             QJsonObject{{"id", "busy"}, {"location", location(3, 7)}}}},
        {"calls", QJsonArray{call("g()", "a", "g"), call("h()", "b", "h"), call("print(x)"),
                             call("g(1)", "a", "g"), call("k()", "c", "k"), call("m()", "", "m")}}};
    const QJsonArray k{QJsonObject{{"qualname", "k"}}};
    Workspace workspace;
    QString error;
    if (!workspace.setSnapshot(
            {{"generation", 1},
             {"entries", QJsonArray{}},
             {"documents", QJsonArray{document("/a.py", "a", {f, QJsonObject{{"qualname", "g"}}}),
                                      document("/c1.py", "c", k), document("/c2.py", "c", k)}}},
            error))
        qFatal("%s", qPrintable(error));
    return workspace;
}

} // namespace

class WorkspaceCallsTest : public QObject {
    Q_OBJECT
private slots:
    void nodeDetailsListLinesTargetsAndUnlinkedCalls() {
        const auto workspace = detailsWorkspace();
        const auto details = workspace.nodeDetails({0, "f"}, "busy");
        QCOMPARE(details.lines, QStringLiteral(u"lines 3–7"));
        QStringList labels;
        for (const auto &target : details.calls)
            labels.append(target.label);
        QCOMPARE(labels, QStringList({"a.g", "b.h", "c.k", "m"}));
        QVERIFY(details.calls[0].chart == ChartRef(0, "g"));
        for (int i = 1; i < details.calls.size(); ++i)
            QVERIFY2(!details.calls[i].chart.has_value(), qPrintable(labels[i]));
        QCOMPARE(details.unlinked, QStringList({"print(x)"}));
        // Double-click keeps its rule: c.k is ambiguous, so it opens nothing; the list still
        // offers a.g.
        QVERIFY(!workspace.target({0, "f"}, "busy").has_value());
    }
    void nodeDetailsOfNodesWithoutCallsOrLines() {
        const auto workspace = detailsWorkspace();
        const auto one = workspace.nodeDetails({0, "f"}, "one");
        QCOMPARE(one.lines, QString("line 3"));
        QVERIFY(one.calls.isEmpty());
        QVERIFY(one.unlinked.isEmpty());
        QVERIFY(workspace.nodeDetails({0, "f"}, "start").lines.isEmpty());
        QVERIFY(workspace.nodeDetails({0, "f"}, "missing").lines.isEmpty());
        const auto graph = workspace.nodeDetails({}, "0#f");
        QVERIFY(graph.lines.isEmpty());
        QVERIFY(graph.calls.isEmpty());
    }
};
QTEST_MAIN(WorkspaceCallsTest)
#include "test_workspacecalls.moc"

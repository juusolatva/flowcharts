#include "workspace.h"

#include <QJsonArray>
#include <QtTest>

using namespace flowcharts;

namespace {

QJsonObject call(const QString &text, const QString &moduleName = {}, const QString &qualname = {},
                 const QString &node = "busy") {
    QJsonObject result{{"node", node}, {"text", text}};
    result["target"] =
        qualname.isEmpty()
            ? QJsonValue()
            : QJsonValue(QJsonObject{{"module", moduleName}, {"qualname", qualname}});
    return result;
}

QJsonObject document(const QString &source, const QString &moduleName, const QJsonArray &charts) {
    return {{"source_text", ""},
            {"document", QJsonObject{{"schema_version", 3},
                                     {"source", source},
                                     {"module_name", moduleName},
                                     {"functions", charts}}}};
}

// a.f's node "busy" (lines 3-7) calls a.g twice, b.h (not in the run), c.k (two files are
// module c), m (no module) and print(x) (unlinked); "one" spans line 3 only; "go" (line 9)
// calls a.g alone; "start" only calls print() (unlinked).
Workspace detailsWorkspace() {
    const auto location = [](int first, int last) {
        return QJsonObject{{"line", first}, {"end_line", last}};
    };
    QJsonObject f{
        {"qualname", "f"},
        {"nodes", QJsonArray{QJsonObject{{"id", "start"}, {"location", QJsonValue::Null}},
                             QJsonObject{{"id", "one"}, {"location", location(3, 3)}},
                             QJsonObject{{"id", "busy"}, {"location", location(3, 7)}},
                             QJsonObject{{"id", "go"}, {"location", location(9, 9)}}}},
        {"calls", QJsonArray{call("g()", "a", "g"), call("h()", "b", "h"), call("print(x)"),
                             call("g(1)", "a", "g"), call("k()", "c", "k"), call("m()", "", "m"),
                             call("g(2)", "a", "g", "go"), call("print()", {}, {}, "start")}}};
    const QJsonArray k{QJsonObject{{"qualname", "k"}}};
    Workspace workspace;
    if (QString error; !workspace.setSnapshot(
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
    void nodesWithLinkedCallsAreMarked() {
        const auto workspace = detailsWorkspace();
        QCOMPARE(workspace.nodesWithCalls({0, "f"}), QSet<QString>({"busy", "go"}));
        QVERIFY(workspace.nodesWithCalls({}).isEmpty()); // every call-graph node is a link
    }
    void nodeTooltipsGiveLinesAndWhereDoubleClickLeads() {
        const auto workspace = detailsWorkspace();
        QCOMPARE(workspace.nodeTooltip({0, "f"}, "go"), QString("line 9\nDouble-click to open g"));
        QCOMPARE(workspace.nodeTooltip({0, "f"}, "busy"), QStringLiteral(u"lines 3–7"));
        QVERIFY(workspace.nodeTooltip({0, "f"}, "start").isEmpty());
        QCOMPARE(workspace.nodeTooltip({}, "0#f"), QString("Double-click to open f"));
        QVERIFY(workspace.nodeTooltip({}, "9#f").isEmpty());
    }
    void callGraphModuleNodesOpenTheModuleChart() {
        // The call graph draws a module chart as the node "<document>#<module>".
        auto scripted = document("/s.py", "s", {});
        auto inner = scripted["document"].toObject();
        inner["module"] = QJsonObject{{"qualname", "<module>"}};
        scripted["document"] = inner;
        Workspace workspace;
        QString error;
        QVERIFY(
            workspace.setSnapshot({{"generation", 1},
                                   {"entries", QJsonArray{}},
                                   {"documents", QJsonArray{document("/a.py", "a", {}), scripted}}},
                                  error));
        QVERIFY(workspace.target({}, "1#<module>") == ChartRef(1, "<module>"));
        QVERIFY(!workspace.target({}, "0#<module>").has_value()); // a.py has no module chart
    }
    void multiFileSharedModulePackageResolvesDistinctTargets() {
        QJsonObject login{
            {"qualname", "Login"},
            {"nodes", QJsonArray{QJsonObject{
                          {"id", "n1"}, {"location", QJsonObject{{"line", 2}, {"end_line", 2}}}}}},
            {"calls", QJsonArray{call("Sign()", "internal/auth", "Sign", "n1")}}};
        QJsonObject sign{{"qualname", "Sign"}};
        Workspace workspace;
        QString error;
        QVERIFY(workspace.setSnapshot(
            {{"generation", 1},
             {"entries", QJsonArray{}},
             {"documents",
              QJsonArray{document("/internal/auth/login.go", "internal/auth", {login}),
                         document("/internal/auth/token.go", "internal/auth", {sign})}}},
            error));
        QVERIFY(workspace.target({0, "Login"}, "n1") == ChartRef(1, "Sign"));
        const auto details = workspace.nodeDetails({0, "Login"}, "n1");
        QCOMPARE(details.calls.size(), 1);
        QCOMPARE(details.calls[0].label, QString("internal/auth.Sign"));
        QVERIFY(details.calls[0].chart == ChartRef(1, "Sign"));
    }
};
QTEST_MAIN(WorkspaceCallsTest)
#include "test_workspacecalls.moc"

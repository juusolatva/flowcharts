#include "workspace.h"

#include <QJsonArray>
#include <QtTest>

using namespace flowcharts;

static QJsonObject fixture() {
    const auto location = [](int first, int last) {
        return QJsonObject{{"line", first}, {"end_line", last}};
    };
    QJsonObject chart{
        {"qualname", "f"},
        {"nodes", QJsonArray{QJsonObject{{"id", "start"}, {"location", QJsonValue::Null}},
                             QJsonObject{{"id", "outer"}, {"location", location(1, 10)}},
                             QJsonObject{{"id", "inner"}, {"location", location(3, 4)}},
                             QJsonObject{{"id", "copy"}, {"location", location(3, 4)}}}},
        {"calls",
         QJsonArray{QJsonObject{{"node", "inner"},
                                {"text", "g"},
                                {"target", QJsonObject{{"module", "a"}, {"qualname", "g"}}}}}}};
    QJsonObject doc{{"schema_version", 3},
                    {"source", "/a.py"},
                    {"module_name", "a"},
                    {"functions", QJsonArray{chart, QJsonObject{{"qualname", "g"}}}}};
    return {{"generation", 1},
            {"entries", QJsonArray{}},
            {"documents", QJsonArray{QJsonObject{{"document", doc}, {"source_text", "hello"}}}}};
}

static QJsonArray edge(int fromDoc, const QString &from, int toDoc, const QString &to) {
    return QJsonArray{QJsonArray{fromDoc, from}, QJsonArray{toDoc, to}};
}

// Two files that both define f, with module charts if asked; the edges are sorted as the
// engine sends them.
static QJsonObject callFixture(bool modules = false) {
    const auto functions = [](const QStringList &names) {
        QJsonArray result;
        for (const auto &name : names)
            result.append(QJsonObject{{"qualname", name}});
        return result;
    };
    const auto moduleChart =
        modules ? QJsonValue(QJsonObject{{"qualname", "<module>"}}) : QJsonValue();
    const auto document = [&moduleChart](const QString &source, const QJsonArray &charts) {
        return QJsonObject{{"source_text", ""},
                           {"document", QJsonObject{{"schema_version", 3},
                                                    {"source", source},
                                                    {"functions", charts},
                                                    {"module", moduleChart}}}};
    };
    const auto entry = [modules](const QString &key, int doc, const QJsonArray &charts) {
        return QJsonObject{{"key", key},
                           {"source", "/" + key + ".py"},
                           {"doc", doc},
                           {"functions", charts},
                           {"has_module", modules}};
    };
    const auto a = functions({"f", "h"});
    const auto b = functions({"f"});
    return {{"generation", 1},
            {"entries", QJsonArray{entry("a", 0, a), entry("b", 1, b)}},
            {"edges", QJsonArray{edge(0, "f", 0, "h"), edge(0, "f", 1, "f"), edge(0, "h", 1, "f")}},
            {"documents", QJsonArray{document("/a.py", a), document("/b.py", b)}}};
}

class WorkspaceTest : public QObject {
    Q_OBJECT
private slots:
    void sourceAndStableIdentity() {
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(fixture(), error));
        QCOMPARE(model.generation(), 1);
        QCOMPARE(model.sourceText(0), QString("hello"));
        QCOMPARE(model.key({0, "f"}), QString("/a.py\nf"));
        QVERIFY(model.findChart("/a.py", "f") == ChartRef(0, "f"));
        QVERIFY(model.chart({-1, {}}).isEmpty());
    }
    void nodeTitlesNameCallGraphFunctions() {
        auto snapshot = fixture();
        auto documents = snapshot["documents"].toArray();
        auto entry = documents[0].toObject();
        auto doc = entry["document"].toObject();
        auto functions = doc["functions"].toArray();
        auto chart = functions[0].toObject();
        auto nodes = chart["nodes"].toArray();
        auto outer = nodes[1].toObject();
        outer["label"] = "if x:\nmore";
        nodes[1] = outer;
        chart["nodes"] = nodes;
        functions[0] = chart;
        doc["functions"] = functions;
        doc["module"] = QJsonObject{{"qualname", "<module>"}};
        entry["document"] = doc;
        documents[0] = entry;
        snapshot["documents"] = documents;
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(snapshot, error));
        QCOMPARE(model.nodeTitle({0, "f"}, "outer"), QString("if x:"));
        QCOMPARE(model.nodeTitle({}, "0#g"), QString("a.g"));
        QCOMPARE(model.nodeTitle({}, "0#<module>"), QString("a (module)"));
        QVERIFY(model.nodeTitle({}, "7#g").isEmpty());
        QVERIFY(model.nodeTitle({0, "f"}, "missing").isEmpty());
    }
    void nodeTitlesFallBackToTheSourceWithoutAModuleName() {
        // A top-level __init__.py has no module name; its call-graph cluster shows the path.
        auto snapshot = fixture();
        auto documents = snapshot["documents"].toArray();
        auto entry = documents[0].toObject();
        auto doc = entry["document"].toObject();
        doc["module_name"] = "";
        doc["source"] = "/pkg/__init__.py";
        doc["module"] = QJsonObject{{"qualname", "<module>"}};
        entry["document"] = doc;
        documents[0] = entry;
        snapshot["documents"] = documents;
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(snapshot, error));
        QCOMPARE(model.nodeTitle({}, "0#g"), QString("/pkg/__init__.py: g"));
        QCOMPARE(model.nodeTitle({}, "0#<module>"), QString("/pkg/__init__.py (module)"));
    }
    void diagnosticsKeepPercentSignsAndOmitMissingLines() {
        auto snapshot = fixture();
        snapshot["entries"] = QJsonArray{QJsonObject{
            {"source", "/odd%2%3.py"},
            {"doc", 0},
            {"skipped",
             QJsonArray{QJsonObject{{"qualname", "f"}, {"message", "syntax error"}, {"line", 4}},
                        QJsonObject{{"qualname", "<module>"},
                                    {"message", "too large"},
                                    {"line", QJsonValue::Null}}}}}};
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(snapshot, error));
        QCOMPARE(model.diagnostics(), QStringList({"/odd%2%3.py:4: f: syntax error",
                                                   "/odd%2%3.py: <module>: too large"}));
    }
    void fileViewsUseStablePathsAndCurrentDiagnostics() {
        auto snapshot = fixture();
        snapshot["entries"] = QJsonArray{QJsonObject{
            {"source", "/a.py"},
            {"doc", 0},
            {"skipped", QJsonArray{QJsonObject{
                            {"qualname", "bad"}, {"message", "invalid break"}, {"line", 4}}}}}};
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(snapshot, error));
        const auto file = model.fileView({"/a.py", {}});
        QVERIFY(file.has_value());
        QCOMPARE(file->document, 0);
        QVERIFY(file->message.isEmpty());
        const auto skipped = model.fileView({"/a.py", "bad"});
        QVERIFY(skipped.has_value());
        QCOMPARE(skipped->line, 4);
        QCOMPARE(skipped->message, QString("invalid break"));
        QVERIFY(!model.fileView({"/gone.py", {}}).has_value());
        snapshot["entries"] = QJsonArray{
            QJsonObject{{"source", "/a.py"}, {"doc", QJsonValue::Null}, {"error", "cannot read"}}};
        QVERIFY(model.setSnapshot(snapshot, error));
        const auto failed = model.fileView({"/a.py", "bad"});
        QVERIFY(failed.has_value());
        QCOMPARE(failed->document, -1);
        QCOMPARE(failed->message, QString("cannot read"));
        QCOMPARE(failed->line, 0);
        snapshot["entries"] = QJsonArray{QJsonObject{{"source", "/a.py"}, {"doc", 0}}};
        QVERIFY(model.setSnapshot(snapshot, error));
        const auto fixed = model.fileView({"/a.py", "bad"});
        QVERIFY(fixed.has_value());
        QCOMPARE(fixed->message, QString(ChartGoneMessage)); // neither skipped nor a chart
        QCOMPARE(fixed->document, 0);
        QCOMPARE(fixed->line, 0);
    }
    void fileViewsOfChartsTellWhetherTheyStillExist() {
        auto snapshot = fixture();
        snapshot["entries"] =
            QJsonArray{QJsonObject{{"source", "/a.py"},
                                   {"doc", 0},
                                   {"functions", QJsonArray{QJsonObject{{"qualname", "f"}}}}}};
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(snapshot, error));
        QVERIFY(model.fileView({"/a.py", "f"})->message.isEmpty());
        QCOMPARE(model.fileView({"/a.py", "<module>"})->message, QString(ChartGoneMessage));
        snapshot["entries"] =
            QJsonArray{QJsonObject{{"source", "/a.py"}, {"doc", 0}, {"has_module", true}}};
        QVERIFY(model.setSnapshot(snapshot, error));
        QVERIFY(model.fileView({"/a.py", "<module>"})->message.isEmpty());
        QCOMPARE(model.fileView({"/a.py", "f"})->message, QString(ChartGoneMessage));
        // A chart of a file that left the workspace is gone; the file alone has no view.
        const auto gone = model.fileView({"/gone.py", "f"});
        QVERIFY(gone.has_value());
        QCOMPARE(gone->document, -1);
        QCOMPARE(gone->message, QString(ChartGoneMessage));
        QVERIFY(!model.fileView({"/gone.py", {}}).has_value());
    }
    void chartForLinePicksTheSmallestEnclosingFunctionElseTheModule() {
        const auto span = [](const QString &name, int first, int last) {
            return QJsonObject{{"qualname", name}, {"line", first}, {"end_line", last}};
        };
        auto snapshot = fixture();
        snapshot["entries"] = QJsonArray{
            QJsonObject{{"source", "/a.py"},
                        {"doc", 0},
                        {"has_module", true},
                        {"functions", QJsonArray{span("outer", 1, 9), span("outer.inner", 3, 5),
                                                 span("tie", 12, 13), span("tie2", 13, 14)}}},
            QJsonObject{{"source", "/b.py"},
                        {"doc", 1},
                        {"has_module", false},
                        {"functions", QJsonArray{span("g", 1, 2)}}},
            QJsonObject{{"source", "/broken.py"}, {"doc", QJsonValue::Null}, {"error", "x"}}};
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(snapshot, error));
        QVERIFY(model.chartForLine(0, 4) == ChartRef(0, "outer.inner"));
        QVERIFY(model.chartForLine(0, 3) == ChartRef(0, "outer.inner"));
        QVERIFY(model.chartForLine(0, 8) == ChartRef(0, "outer"));
        QVERIFY(model.chartForLine(0, 13) == ChartRef(0, "tie"));
        QVERIFY(model.chartForLine(0, 10) == ChartRef(0, "<module>"));
        QVERIFY(model.chartForLine(1, 2) == ChartRef(1, "g"));
        QVERIFY(!model.chartForLine(1, 7).has_value());
        QVERIFY(!model.chartForLine(-1, 1).has_value());
        QVERIFY(!model.chartForLine(5, 1).has_value());
    }
    void choosesSmallestSpanAndKeepsFirstFinallyCopy() {
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(fixture(), error));
        QCOMPARE(model.nodeForLine({0, "f"}, 3), QString("inner"));
        QCOMPARE(model.nodeForLine({0, "f"}, 8), QString("outer"));
        QVERIFY(model.nodeForLine({0, "f"}, 99).isEmpty());
        QCOMPARE(model.node({0, "f"}, "inner")["location"].toObject()["line"].toInt(), 3);
    }
    void resolvesCallAndCallgraphNavigation() {
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(fixture(), error));
        QVERIFY(model.target({0, "f"}, "inner") == ChartRef(0, "g"));
        QVERIFY(model.target({}, "0#f") == ChartRef(0, "f"));
        QVERIFY(!model.target({}, "-1#f").has_value());
        QVERIFY(!model.target({}, "oops#f").has_value());
        for (const auto &id : {"", "0", "#f", "0#", "0#missing", "999#f"})
            QVERIFY2(!model.target({}, id).has_value(), id);
        QVERIFY(!model.target({0, "f"}, "outer").has_value());
    }
    void callersAndCalleesNameRepeatedFunctionsWithTheirFile() {
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(callFixture(), error));
        QCOMPARE(model.callees({0, "f"}),
                 QVector<FunctionLink>({{{0, "h"}, "h"}, {{1, "f"}, "f (b)"}}));
        QCOMPARE(model.callers({1, "f"}),
                 QVector<FunctionLink>({{{0, "f"}, "f (a)"}, {{0, "h"}, "h"}}));
        QCOMPARE(model.callers({0, "h"}), QVector<FunctionLink>({{{0, "f"}, "f (a)"}}));
        QVERIFY(model.callees({1, "f"}).isEmpty());
    }
    void unknownChartsAndTheCallGraphHaveNoCallersOrCallees() {
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(callFixture(), error));
        QVERIFY(model.callers({5, "zz"}).isEmpty());
        QVERIFY(model.callees({5, "zz"}).isEmpty());
        QVERIFY(model.callers({}).isEmpty());
        QVERIFY(model.callees({}).isEmpty());
    }
    void moduleChartsInSeveralFilesAreNamedWithTheirFile() {
        auto snapshot = callFixture(true);
        snapshot["edges"] = QJsonArray{edge(0, "<module>", 1, "f"), edge(1, "<module>", 1, "f")};
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(snapshot, error));
        QCOMPARE(model.callers({1, "f"}),
                 QVector<FunctionLink>(
                     {{{0, "<module>"}, "<module> (a)"}, {{1, "<module>"}, "<module> (b)"}}));
    }
    void edgesToUnknownChartsOrMalformedEdgesAreIgnored() {
        auto snapshot = callFixture(true);
        snapshot["edges"] = QJsonArray{
            edge(0, "<module>", 9, "x"),
            edge(9, "x", 0, "h"),
            edge(0, "<module>", 1, "missing"),
            edge(1, "missing", 0, "h"),
            edge(0, "<module>", 0, "h"),
            QJsonArray{QJsonArray{0.5, "f"}, QJsonArray{0, "h"}},
            QJsonArray{QJsonArray{0, "<module>"}, QJsonArray{1e12, "f"}},
            QJsonArray{QJsonArray{0, "<module>"}},
            QJsonArray{QJsonArray{0}, QJsonArray{0, "h"}},
            QJsonArray{QJsonArray{"0", "<module>"}, QJsonArray{0, "h"}},
            "edge",
        };
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(snapshot, error));
        QCOMPARE(model.callees({0, "<module>"}), QVector<FunctionLink>({{{0, "h"}, "h"}}));
        QCOMPARE(model.callers({0, "h"}),
                 QVector<FunctionLink>({{{0, "<module>"}, "<module> (a)"}}));
        QVERIFY(model.callees({9, "x"}).isEmpty());
        QVERIFY(model.callees({1, "missing"}).isEmpty());
        snapshot.remove("edges");
        QVERIFY(model.setSnapshot(snapshot, error));
        QVERIFY(model.callers({0, "h"}).isEmpty());
    }
    void rejectsUnknownSchemaAndMalformedSnapshotsAtomically() {
        Workspace model;
        QString error;
        QVERIFY(model.setSnapshot(fixture(), error));
        QVERIFY(!model.setSnapshot({}, error));
        QCOMPARE(model.generation(), 1);
        auto snapshot = fixture();
        auto documents = snapshot["documents"].toArray();
        auto entry = documents[0].toObject();
        auto doc = entry["document"].toObject();
        doc["schema_version"] = 99;
        entry["document"] = doc;
        documents[0] = entry;
        snapshot["documents"] = documents;
        QVERIFY(!model.setSnapshot(snapshot, error));
        QVERIFY(error.contains("schema"));
    }
};
QTEST_GUILESS_MAIN(WorkspaceTest)
#include "test_workspace.moc"

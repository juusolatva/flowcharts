#include "callspanel.h"
#include "chartbrowser.h"
#include "charttree.h"
#include "commandline.h"
#include "graphview.h"
#include "mainwindow.h"
#include "sourceview.h"

#include <QAction>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QGraphicsItem>
#include <QGraphicsScene>
#include <QLabel>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTreeView>
#include <QTreeWidget>
#include <QtTest>

#include <algorithm>

using namespace flowcharts;

static bool hasNode(const GraphView *view, const QString &prefix) {
    const auto items = view->scene()->items();
    return std::any_of(items.cbegin(), items.cend(), [&prefix](const QGraphicsItem *item) {
        return item->data(0).toString().startsWith(prefix);
    });
}

static void writeSource(const QString &path, const QByteArray &text) {
    QFile file(path);
    QVERIFY(file.open(QIODevice::WriteOnly));
    QCOMPARE(file.write(text), text.size());
}

// The launcher's own default: the real Python worker from this checkout, or the frozen engine
// of a release package when FLOWCHARTS_TEST_APP_DIR names the directory of its executable.
static LaunchOptions defaultEngine() {
    QCommandLineParser parser;
    configureCommandLine(parser);
    parser.process(QStringList{"flowcharts-desktop"});
    const auto package = qEnvironmentVariable("FLOWCHARTS_TEST_APP_DIR");
    auto options = launchOptions(parser, FLOWCHARTS_PROJECT_DIR, package);
    // QFileInfo compares whole paths, without regard to case on Windows.
    const QFileInfo engineDirectory(QFileInfo(options.program).absolutePath());
    if (!package.isEmpty() && engineDirectory != QFileInfo(QDir(package).filePath("engine")))
        qFatal("No packaged engine in FLOWCHARTS_TEST_APP_DIR=%s", qPrintable(package));
    return options;
}

static bool realEngineAvailable() {
    return !defaultEngine().program.isEmpty();
}

// Restores the current directory when a test that changes it returns or fails.
struct CurrentDirectory {
    QString previous = QDir::currentPath();
    CurrentDirectory() = default;
    CurrentDirectory(const CurrentDirectory &) = delete;
    CurrentDirectory &operator=(const CurrentDirectory &) = delete;
    ~CurrentDirectory() { QDir::setCurrent(previous); }
};

class IntegrationTest : public QObject {
    Q_OBJECT
private slots:
    void fileViewSurvivesRefresh_data() {
        QTest::addColumn<bool>("skipped");
        QTest::addColumn<bool>("previousChart");
        QTest::newRow("file-after-chart") << false << true;
        QTest::newRow("file-after-callgraph") << false << false;
        QTest::newRow("skipped-after-chart") << true << true;
        QTest::newRow("skipped-after-callgraph") << true << false;
    }
    void fileViewSurvivesRefresh() {
        QFETCH(bool, skipped);
        QFETCH(bool, previousChart);
        if (!realEngineAvailable())
            QSKIP("uv or a packaged engine is needed for the real worker integration test");
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        writeSource(directory.filePath("previous.py"), "def previous():\n    pass\n");
        const auto path = directory.filePath("z.py");
        const QByteArray text = "def selected():\n    pass\n\ndef broken():\n    break\n";
        writeSource(path, text);
        const auto engine = defaultEngine();
        MainWindow window(engine.program, engine.arguments, engine.workingDirectory);
        window.show();
        window.openPaths({directory.path()});
        auto *graph = window.findChild<GraphView *>();
        auto *source = window.findChild<SourceView *>();
        auto *browser = window.findChild<ChartBrowser *>();
        auto *tree = browser->findChild<QTreeView *>();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#previous"), 15000);
        if (previousChart) {
            browser->chartSelected(0, "previous");
            QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "previous#start"), 10000);
        }
        auto file = tree->model()->index(2, 0);
        QCOMPARE(QDir::fromNativeSeparators(file.data(ChartTreeRole::Source).toString()), path);
        auto selected = skipped ? tree->model()->index(1, 0, file) : file;
        QVERIFY(selected.isValid());
        const auto selectedLabel = selected.data().toString();
        tree->setCurrentIndex(selected);
        QCOMPARE(source->toPlainText(), QString::fromUtf8(text));
        const int line = skipped ? source->extraSelections().first().cursor.blockNumber() : 0;

        // Inserting an earlier file also shifts the selected file's document index.
        writeSource(directory.filePath("a.py"), "def added():\n    pass\n");
        writeSource(path, "# edited\n\n" + text);
        QTRY_VERIFY_WITH_TIMEOUT(source->toPlainText().contains("# edited"), 10000);
        QVERIFY(!hasNode(graph, "previous#start"));
        QVERIFY(!hasNode(graph, "0#previous"));
        QCOMPARE(tree->currentIndex().data().toString(), selectedLabel);
        if (skipped) {
            QCOMPARE(source->extraSelections().size(), 1);
            QCOMPARE(source->extraSelections().first().cursor.blockNumber(), line + 2);
        }
    }
    void historyDropsDeletedCharts_data() {
        QTest::addColumn<bool>("currentDeleted");
        QTest::newRow("inactive") << false;
        QTest::newRow("current") << true;
    }
    void historyDropsDeletedCharts() {
        QFETCH(bool, currentDeleted);
        if (!realEngineAvailable())
            QSKIP("uv or a packaged engine is needed for the real worker integration test");
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        const auto path = directory.filePath("history.py");
        writeSource(
            path, "def first():\n    pass\n\ndef removed():\n    pass\n\ndef last():\n    pass\n");
        const auto engine = defaultEngine();
        MainWindow window(engine.program, engine.arguments, engine.workingDirectory);
        window.openPaths({path});
        auto *graph = window.findChild<GraphView *>();
        auto *source = window.findChild<SourceView *>();
        auto *browser = window.findChild<ChartBrowser *>();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#first"), 15000);
        for (const auto &name : {"first", "removed", "last"})
            browser->chartSelected(0, name);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "last#start"), 10000);
        QAction *back = nullptr;
        QAction *forward = nullptr;
        for (auto *action : window.findChildren<QAction *>()) {
            if (action->text() == "Back")
                back = action;
            if (action->text() == "Forward")
                forward = action;
        }
        QVERIFY(back && forward);
        if (currentDeleted) {
            back->trigger();
            QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "removed#start"), 10000);
        }
        writeSource(path, "# edited\ndef first():\n    pass\n\ndef last():\n    pass\n");
        QTRY_VERIFY_WITH_TIMEOUT(source->toPlainText().contains("# edited"), 10000);
        if (currentDeleted) {
            // A notice stands where the chart was: Back and Forward lead to its neighbours.
            QTRY_COMPARE_WITH_TIMEOUT(graph->message(), QString(ChartGoneMessage), 10000);
            QVERIFY(forward->isEnabled());
            back->trigger();
            QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "first#start"), 10000);
            forward->trigger();
        }
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "last#start"), 10000);
        back->trigger();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "first#start"), 10000);
        back->trigger();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#first"), 10000);
        QVERIFY(!back->isEnabled());
        forward->trigger();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "first#start"), 10000);
        forward->trigger();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "last#start"), 10000);
        QVERIFY(!forward->isEnabled());
    }
    void removedChartsShowANoticeUntilTheyReturn() {
        if (!realEngineAvailable())
            QSKIP("uv or a packaged engine is needed for the real worker integration test");
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        const auto path = directory.filePath("gone.py");
        const QString kept = "def kept():\n    pass\n\n";
        const QString last = "\ndef last():\n    pass\n";
        writeSource(path, (kept + "def going():\n    pass\n" + last).toUtf8());
        const auto engine = defaultEngine();
        MainWindow window(engine.program, engine.arguments, engine.workingDirectory);
        window.openPaths({path});
        auto *graph = window.findChild<GraphView *>();
        auto *source = window.findChild<SourceView *>();
        auto *browser = window.findChild<ChartBrowser *>();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#going"), 15000);
        QAction *back = nullptr;
        QAction *forward = nullptr;
        for (auto *action : window.findChildren<QAction *>()) {
            if (action->text() == "Back")
                back = action;
            if (action->text() == "Forward")
                forward = action;
        }
        QVERIFY(back && forward);
        browser->chartSelected(0, "going");
        browser->chartSelected(0, "last");
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "last#start"), 10000);
        back->trigger();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "going#start"), 10000);
        // Back from a file view returns to the chart shown before it.
        browser->fileSelected(path, {});
        QVERIFY(back->isEnabled());
        back->trigger();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "going#start"), 10000);
        graph->zoom(1.7);
        const auto zoomed = graph->transform();
        writeSource(path, (kept + last).toUtf8());
        QTRY_COMPARE_WITH_TIMEOUT(graph->message(), QString(ChartGoneMessage), 10000);
        QCOMPARE(source->toPlainText(), kept + last);
        // Back in its place in the history: last is still ahead.
        writeSource(path, (kept + "def going():\n    return 1\n" + last).toUtf8());
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "going#start"), 10000);
        QCOMPARE(graph->transform(), zoomed); // the view it had before the notice
        QVERIFY(forward->isEnabled());
        forward->trigger();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "last#start"), 10000);
        back->trigger();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "going#start"), 10000);
        // A skipped function that gets fixed is charted too.
        writeSource(path, (kept + "def going():\n    break\n" + last).toUtf8());
        QTRY_VERIFY_WITH_TIMEOUT(graph->message().contains("skipped"), 10000);
        writeSource(path, (kept + "def going():\n    return 2\n" + last).toUtf8());
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "going#start"), 10000);
    }
    void callsPanelFollowsTheOpenChart() {
        if (!realEngineAvailable())
            QSKIP("uv or a packaged engine is needed for the real worker integration test");
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        writeSource(directory.filePath("app.py"),
                    "import lib\n\ndef caller():\n    return lib.target()\n");
        writeSource(directory.filePath("lib.py"), "def target():\n    return 7\n");
        const auto engine = defaultEngine();
        MainWindow window(engine.program, engine.arguments, engine.workingDirectory);
        window.show();
        window.openPaths({directory.path()});
        auto *graph = window.findChild<GraphView *>();
        auto *browser = window.findChild<ChartBrowser *>();
        auto *panel = window.findChild<CallsPanel *>();
        QVERIFY(panel);
        auto *tree = panel->findChild<QTreeWidget *>();
        const auto *message = panel->findChild<QLabel *>();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "1#target"), 15000);
        QVERIFY(message->isVisible());
        QVERIFY(!tree->isVisible());

        browser->chartSelected(1, "target");
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "target#start"), 10000);
        QVERIFY(tree->isVisible());
        QCOMPARE(tree->topLevelItem(0)->text(0), QString("Called by (1)"));
        QCOMPARE(tree->topLevelItem(1)->text(0), QString("Calls (0)"));
        auto *caller = tree->topLevelItem(0)->child(0);
        QCOMPARE(caller->text(0), QString("caller"));

        tree->setFocus();
        tree->setCurrentItem(caller);
        QTest::keyClick(tree, Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "caller#start"), 10000);
        QCOMPARE(tree->topLevelItem(0)->text(0), QString("Called by (0)"));
        QCOMPARE(tree->topLevelItem(1)->text(0), QString("Calls (1)"));
        QCOMPARE(tree->topLevelItem(1)->child(0)->text(0), QString("target"));

        // The selected node's calls lead to their charts; its lines show in the status bar.
        QString callNode;
        for (auto *item : graph->scene()->items()) {
            if (item->data(0).toString().startsWith("caller#L4"))
                callNode = item->data(0).toString();
        }
        QVERIFY(!callNode.isEmpty());
        graph->selectNode(callNode);
        const auto *selection = window.findChild<QLabel *>("selection");
        QVERIFY(selection->text().contains("line 4"));
        QVERIFY(selection->text().contains("Double-click to open"));
        QCOMPARE(tree->topLevelItem(0)->text(0), QString("This node calls (1)"));
        auto *link = tree->topLevelItem(0)->child(0);
        QCOMPARE(link->text(0), QStringLiteral(u"→ lib.target"));
        graph->selectNode({});
        QCOMPARE(tree->topLevelItem(0)->text(0), QString("Called by (0)"));
        graph->selectNode(callNode);
        tree->setCurrentItem(tree->topLevelItem(0)->child(0));
        QTest::keyClick(tree, Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "target#start"), 10000);

        browser->fileSelected(QDir(directory.path()).filePath("lib.py"), {});
        QVERIFY(message->isVisible());
        QVERIFY(!tree->isVisible());
    }
    void goMultiFilePackageLinksAcrossFiles() {
        if (!realEngineAvailable())
            QSKIP("uv or a packaged engine is needed for the real worker integration test");
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        QVERIFY(QDir(directory.path()).mkpath("internal/auth"));
        QVERIFY(QDir(directory.path()).mkpath("vendor/dep"));
        writeSource(directory.filePath("internal/auth/login.go"),
                    "package auth\n\nfunc Login() {\n    signToken()\n}\n");
        writeSource(directory.filePath("internal/auth/token.go"),
                    "package auth\n\nfunc signToken() {}\n");
        writeSource(directory.filePath("vendor/dep/dep.go"), "package dep\n\nfunc Vendored() {}\n");
        const auto engine = defaultEngine();
        MainWindow window(engine.program, engine.arguments, engine.workingDirectory);
        window.show();
        window.openPaths({directory.path()});
        const auto *graph = window.findChild<GraphView *>();
        auto *browser = window.findChild<ChartBrowser *>();
        const auto *panel = window.findChild<CallsPanel *>();
        QVERIFY(panel);
        auto *tree = panel->findChild<QTreeWidget *>();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#Login"), 15000);
        QVERIFY(hasNode(graph, "1#signToken"));
        QVERIFY(!hasNode(graph, "2#Vendored"));

        browser->chartSelected(1, "signToken");
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "signToken#start"), 10000);
        QCOMPARE(tree->topLevelItem(0)->text(0), QString("Called by (1)"));
        auto *caller = tree->topLevelItem(0)->child(0);
        QCOMPARE(caller->text(0), QString("Login"));

        tree->setFocus();
        tree->setCurrentItem(caller);
        QTest::keyClick(tree, Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "Login#start"), 10000);
        QCOMPARE(tree->topLevelItem(1)->text(0), QString("Calls (1)"));
        QCOMPARE(tree->topLevelItem(1)->child(0)->text(0), QString("signToken"));
    }
    void sourceLinesOutsideTheChartOpenTheirFunction() {
        if (!realEngineAvailable())
            QSKIP("uv or a packaged engine is needed for the real worker integration test");
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        const auto path = directory.filePath("lines.py");
        writeSource(path, "def first():\n    return 1\n\n"
                          "def second(value):\n    if value:\n        return 2\n    return 0\n\n"
                          "print(first())\n");
        const auto engine = defaultEngine();
        MainWindow window(engine.program, engine.arguments, engine.workingDirectory);
        window.show();
        window.openPaths({path});
        auto *graph = window.findChild<GraphView *>();
        auto *source = window.findChild<SourceView *>();
        auto *browser = window.findChild<ChartBrowser *>();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#first"), 15000);
        // The call graph has no source; a click on the empty pane keeps its selection.
        graph->selectNode("0#first");
        source->lineClicked(1);
        QCOMPARE(graph->selectedNode(), QString("0#first"));
        // A click before a chart opened from the tree is drawn selects its node once it is.
        browser->chartSelected(0, "first");
        source->lineClicked(2);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "first#start"), 10000);
        QTRY_VERIFY_WITH_TIMEOUT(graph->selectedNode().startsWith("first#L2"), 10000);

        // A line of another function opens it and selects the line's node.
        source->lineClicked(6);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "second#start"), 10000);
        QTRY_VERIFY_WITH_TIMEOUT(graph->selectedNode().startsWith("second#L6"), 10000);
        QCOMPARE(source->extraSelections().size(), 1);
        QCOMPARE(source->extraSelections().first().cursor.blockNumber(), 5);

        // A second click while the opened chart is still being laid out wins.
        source->lineClicked(1);
        source->lineClicked(2);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "first#start"), 10000);
        QTRY_VERIFY_WITH_TIMEOUT(graph->selectedNode().startsWith("first#L2"), 10000);

        // Top-level code opens the module chart.
        source->lineClicked(9);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "<module>#start"), 10000);
        QTRY_VERIFY_WITH_TIMEOUT(graph->selectedNode().startsWith("<module>#L9"), 10000);

        // Lines the shown chart covers select its node without navigating. The module chart's
        // start node spans the file, and a def statement spans its function, as in the browser.
        source->lineClicked(3);
        QCOMPARE(graph->selectedNode(), QString("<module>#start"));
        source->lineClicked(6);
        QVERIFY(graph->selectedNode().startsWith("<module>#L4"));
        QTest::qWait(300);
        QVERIFY(hasNode(graph, "<module>#start"));

        // The file view opens the function too.
        // The tree's own spelling of the path, which is native on Windows.
        const auto *tree = browser->findChild<QTreeView *>();
        browser->fileSelected(tree->model()->index(1, 0).data(ChartTreeRole::Source).toString(),
                              {});
        QVERIFY(!hasNode(graph, "<module>#start"));
        source->lineClicked(2);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "first#start"), 10000);
        QTRY_VERIFY_WITH_TIMEOUT(graph->selectedNode().startsWith("first#L2"), 10000);

        // Without a module chart, a line outside every function only clears the selection.
        const auto plain = directory.filePath("plain.py");
        writeSource(plain, "def only():\n    pass\n\n# gap\n\ndef other():\n    pass\n");
        window.openPaths({plain});
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#only"), 10000);
        browser->chartSelected(0, "only");
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "only#start"), 10000);
        source->lineClicked(2);
        QVERIFY(!graph->selectedNode().isEmpty());
        source->lineClicked(4);
        QVERIFY(graph->selectedNode().isEmpty());
        QTest::qWait(300);
        QVERIFY(hasNode(graph, "only#start"));
        // A newer click that clears the selection also wins over a pending one.
        source->lineClicked(7);
        source->lineClicked(4);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "other#start"), 10000);
        QTest::qWait(300);
        QVERIFY(graph->selectedNode().isEmpty());
    }
    void chartOptionsReanalyseAndKeepTheOpenChart() {
        if (!realEngineAvailable())
            QSKIP("uv or a packaged engine is needed for the real worker integration test");
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        writeSource(directory.filePath("opts.py"),
                    "def caller(value):\n    return value\n\nprint(caller(1))\n");
        writeSource(directory.filePath("skipped_test.py"), "def ignored():\n    pass\n");
        const auto engine = defaultEngine();
        MainWindow window(engine.program, engine.arguments, engine.workingDirectory);
        ChartSettings settings;
        settings.exclude = {"*_test.py"};
        window.setChartSettings(settings);
        window.show();
        window.openPaths({directory.path()});
        auto *graph = window.findChild<GraphView *>();
        auto *browser = window.findChild<ChartBrowser *>();
        const auto *tree = browser->findChild<QTreeView *>();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#caller"), 15000);
        // The excluded file is not in the workspace.
        QCOMPARE(tree->model()->rowCount(), 2);
        const auto file = tree->model()->index(1, 0);
        QCOMPARE(file.data().toString(), QString("opts.py"));
        QCOMPARE(tree->model()->index(1, 0, file).data().toString(), QString("<module>"));
        browser->chartSelected(0, "caller");
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "caller#start"), 10000);

        QAction *moduleAction = nullptr;
        for (auto *action : window.findChildren<QAction *>()) {
            if (action->objectName() == "showModule")
                moduleAction = action;
        }
        QVERIFY(moduleAction && moduleAction->isChecked());
        moduleAction->trigger();
        QTRY_COMPARE_WITH_TIMEOUT(tree->model()->rowCount(tree->model()->index(1, 0)), 1, 10000);
        QCOMPARE(tree->model()->index(0, 0, tree->model()->index(1, 0)).data().toString(),
                 QString("caller"));
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "caller#start"), 10000);
        QCOMPARE(tree->currentIndex().data().toString(), QString("caller"));
    }
    void defaultWorkerIgnoresLaunchDirectory() {
        if (!realEngineAvailable())
            QSKIP("uv or a packaged engine is needed for the real worker integration test");
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        // A checkout that ships its own `pyflowcharts` package, as an untrusted one could.
        const auto marker = directory.filePath("imported");
        QVERIFY(QDir(directory.path()).mkpath("pyflowcharts/desktop"));
        writeSource(directory.filePath("pyflowcharts/__init__.py"),
                    "open(r'" + marker.toUtf8() + "', 'w').close()\n");
        writeSource(directory.filePath("pyflowcharts/desktop/__init__.py"), "");
        writeSource(directory.filePath("pyflowcharts/desktop/__main__.py"), "");
        writeSource(directory.filePath("source.py"), "def inside():\n    pass\n");
        CurrentDirectory restore;
        QVERIFY(QDir::setCurrent(directory.path()));
        const auto engine = defaultEngine();
        MainWindow window(engine.program, engine.arguments, engine.workingDirectory);
        // Source paths stay relative to the launch directory, not the worker's.
        window.openPaths({"source.py"});
        auto *graph = window.findChild<GraphView *>();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#inside"), 15000);
        QVERIFY(!QFile::exists(marker));
    }
    void realWorkerRendersNavigatesAndReloads() {
        if (!realEngineAvailable())
            QSKIP("uv or a packaged engine is needed for the real worker integration test");
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        const auto path = directory.filePath(QString::fromUtf8("café.py"));
        const QByteArray text =
            "def target():\n    return 7\n\n"
            "def caller(value):\n    if value:\n        return target()\n    return 0\n\n"
            "caller(True)\n";
        writeSource(path, text);
        const auto engine = defaultEngine();
        MainWindow window(engine.program, engine.arguments, engine.workingDirectory);
        window.show();
        window.openPaths({path});
        auto *graph = window.findChild<GraphView *>();
        auto *source = window.findChild<SourceView *>();
        auto *browser = window.findChild<ChartBrowser *>();
        QVERIFY(graph && source && browser);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#caller"), 15000);
        browser->chartSelected(0, "caller");
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "caller#start"), 10000);
        QVERIFY(source->toPlainText().contains("return target()"));
        QString callNode;
        for (auto *item : graph->scene()->items()) {
            if (item->data(0).toString().startsWith("caller#L6"))
                callNode = item->data(0).toString();
        }
        QVERIFY(!callNode.isEmpty());
        graph->selectNode(callNode);
        QVERIFY(!source->extraSelections().isEmpty());
        graph->nodeActivated(callNode);
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "target#start"), 10000);
        browser->chartSelected(0, "caller");
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "caller#start"), 10000);
        graph->selectNode(callNode);
        graph->zoom(1.7);
        const auto transform = graph->transform();
        QSignalSpy selections(graph, &GraphView::nodeSelected);
        writeSource(path, text + "\n# edited\n");
        QTRY_VERIFY_WITH_TIMEOUT(source->toPlainText().contains("# edited"), 10000);
        QTRY_VERIFY_WITH_TIMEOUT(!selections.isEmpty(), 10000);
        QCOMPARE(graph->transform(), transform);
        QCOMPARE(graph->selectedNode(), callNode);

        // Reload must not clear its own input list when passed the stored paths.
        QAction *reload = nullptr;
        for (auto *action : window.findChildren<QAction *>()) {
            if (action->shortcut() == QKeySequence::Refresh)
                reload = action;
        }
        QVERIFY(reload);
        reload->trigger();
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "0#caller"), 10000);
        browser->chartSelected(0, "caller");
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(graph, "caller#start"), 10000);
        if (const auto screenshot = qEnvironmentVariable("FLOWCHARTS_SCREENSHOT");
            !screenshot.isEmpty())
            QVERIFY(window.grab().save(screenshot));
    }
};
QTEST_MAIN(IntegrationTest)
#include "test_integration.moc"

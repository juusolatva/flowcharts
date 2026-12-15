// How the window treats the engine's graph answers and refresh failures, against the fake engine.
#include "chartbrowser.h"
#include "graphview.h"
#include "mainwindow.h"

#include <QDockWidget>
#include <QGraphicsItem>
#include <QGraphicsScene>
#include <QLabel>
#include <QPlainTextEdit>
#include <QSignalSpy>
#include <QtTest>

#include <algorithm>

using namespace flowcharts;

namespace {
QString fakeEngine() {
    return QCoreApplication::applicationDirPath() + "/fake-engine";
}

bool hasNode(const GraphView &view, const QString &id) {
    const auto items = view.scene()->items();
    return std::any_of(items.cbegin(), items.cend(),
                       [&id](const QGraphicsItem *item) { return item->data(0).toString() == id; });
}

QString engineStatus(const MainWindow &window) {
    return window.findChild<QLabel *>("engineStatus")->text();
}

QString diagnostics(const MainWindow &window) {
    const auto *dock = window.findChild<QDockWidget *>("diagnosticsDock");
    return dock->findChild<QPlainTextEdit *>()->toPlainText();
}

const QString CallGraphTitle = "Call graph — Flowcharts";
const QString LayingOut = "Laying out graph…";
} // namespace

class MainWindowGraphTest : public QObject {
    Q_OBJECT
private slots:
    void graphsOfTheCurrentGenerationAreDrawn() {
        MainWindow window(fakeEngine(), {"--graph-layout"});
        window.show();
        const auto *graph = window.findChild<GraphView *>();
        window.openPaths({"/project"});
        QTRY_VERIFY(hasNode(*graph, "callgraph"));
        QVERIFY(graph->message() != LayingOut);
    }
    void openingOtherPathsFitsTheirCallGraph() {
        // Only a chart that returns in the same workspace keeps its view.
        MainWindow window(fakeEngine(), {"--graph-layout"});
        window.show();
        auto *graph = window.findChild<GraphView *>();
        window.openPaths({"/project"});
        QTRY_VERIFY(hasNode(*graph, "callgraph"));
        const auto fitted = graph->transform();
        graph->zoom(1.7);
        window.openPaths({"/other"});
        QTRY_VERIFY(hasNode(*graph, "callgraph"));
        QCOMPARE(graph->transform(), fitted);
    }
    void graphsOfAnotherGenerationAreDropped() {
        // The answer takes longer than the 500 ms after which the status reads "Working…", so
        // "Ready" afterwards means the window has handled it.
        MainWindow window(fakeEngine(),
                          {"--graph-layout", "--graph-generation=99", "--graph-delay=800"});
        window.show();
        const auto *graph = window.findChild<GraphView *>();
        QSignalSpy drawn(graph, &GraphView::nodeSelected); // emitted by every drawn graph
        window.openPaths({"/project"});
        QTRY_COMPARE(window.windowTitle(), CallGraphTitle);
        QTRY_COMPARE(engineStatus(window), QString("Working…"));
        QTRY_COMPARE(engineStatus(window), QString("Ready"));
        QVERIFY(drawn.isEmpty());
        QCOMPARE(graph->message(), LayingOut);
        QVERIFY(diagnostics(window).isEmpty());
    }
    void answersToReplacedGraphRequestsAreDropped() {
        MainWindow window(fakeEngine(), {"--graph-layout", "--graph-delay=1000", "--with-chart"});
        window.show();
        const auto *graph = window.findChild<GraphView *>();
        auto *browser = window.findChild<ChartBrowser *>();
        QSignalSpy drawn(graph, &GraphView::nodeSelected); // emitted by every drawn graph
        window.openPaths({"/project"});
        QTRY_COMPARE(window.windowTitle(), CallGraphTitle);
        emit browser->chartSelected(0, "f"); // while the call graph's layout is on its way
        QCOMPARE(window.windowTitle(), QString("f — /a.py — Flowcharts"));
        // The engine answers in order, so once f is drawn the call graph's answer was handled.
        QTRY_VERIFY_WITH_TIMEOUT(hasNode(*graph, "f"), 5000);
        QCOMPARE(drawn.size(), 1);
    }
    void failedGraphShowsTheEngineMessage() {
        MainWindow window(fakeEngine(), {"--graph-fails"});
        window.show();
        const auto *graph = window.findChild<GraphView *>();
        window.openPaths({"/project"});
        QTRY_VERIFY(graph->message().contains("layout failed"));
        QVERIFY(diagnostics(window).contains("layout failed"));
    }
    void malformedLayoutShowsTheParseError() {
        MainWindow window(fakeEngine(), {"--graph-bad-layout"});
        window.show();
        const auto *graph = window.findChild<GraphView *>();
        window.openPaths({"/project"});
        QTRY_VERIFY(graph->message().contains("Invalid Graphviz bounding box"));
        QVERIFY(diagnostics(window).contains("Invalid Graphviz bounding box"));
    }
    void refreshErrorsAreReportedAgainWhenTheyChangeOrReturn() {
        // One refresh a second: a, a (quiet), b (changed), b (quiet), ok, b (after recovery).
        MainWindow window(fakeEngine(), {"--refresh-script=a,a,b,b,ok,b"});
        window.show();
        window.openPaths({"/project"});
        QTRY_VERIFY_WITH_TIMEOUT(diagnostics(window).count("refresh failed: b") == 2, 15000);
        QTest::qWait(1500);
        QCOMPARE(diagnostics(window).count("refresh failed: a"), 1);
        QCOMPARE(diagnostics(window).count("refresh failed: b"), 2);
    }
};
QTEST_MAIN(MainWindowGraphTest)
#include "test_mainwindowgraph.moc"

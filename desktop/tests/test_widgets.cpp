#include "callspanel.h"
#include "graphview.h"
#include "sourceview.h"

#include <QGraphicsItem>
#include <QLabel>
#include <QScrollBar>
#include <QSignalSpy>
#include <QTextDocument>
#include <QTreeWidget>
#include <QtTest>

using namespace flowcharts;

static GraphLayout graph() {
    GraphLayout result;
    result.bounds = QRectF(0, 0, 1000, 1000);
    Drawing drawing;
    drawing.hitShape.addRect(40, 40, 60, 40);
    drawing.bounds = drawing.hitShape.boundingRect().adjusted(-3, -3, 3, 3);
    result.nodes.append({"node", drawing});
    return result;
}

class WidgetsTest : public QObject {
    Q_OBJECT
private slots:
    void nodeTooltipsArePlainText() {
        GraphView view;
        auto layout = graph();
        layout.nodes[0].tooltip = "<module> calls <b>g</b>";
        layout.nodes.append({"quiet", layout.nodes[0].drawing, {}});
        view.setGraph(layout, "a.py/f");
        QStringList tips;
        for (const auto *item : view.scene()->items()) {
            if (item->data(0).toString() == "node")
                tips.prepend(item->toolTip());
            else if (item->data(0).toString() == "quiet")
                tips.append(item->toolTip());
        }
        QCOMPARE(tips, QStringList({Qt::convertFromPlainText("<module> calls <b>g</b>"), ""}));
    }
    void retainsZoomAndSelectionOnlyForSameChart() {
        GraphView view;
        view.resize(600, 400);
        view.show();
        view.setGraph(graph(), "a.py/f");
        view.zoom(1.4);
        view.selectNode("node");
        auto transform = view.transform();
        auto center = view.mapToScene(view.viewport()->rect().center());
        view.setGraph(graph(), "a.py/f");
        QCOMPARE(view.transform(), transform);
        QCOMPARE(view.selectedNode(), QString("node"));
        QVERIFY(QLineF(center, view.mapToScene(view.viewport()->rect().center())).length() < 4);
        view.setGraph(graph(), "a.py/g");
        QVERIFY(view.selectedNode().isEmpty());
        QVERIFY(view.transform() != transform);
    }
    void keepsTheViewOfAChartThatReturnsAfterANotice() {
        GraphView view;
        view.resize(600, 400);
        view.show();
        view.setGraph(graph(), "a.py/f");
        view.zoom(1.4);
        view.selectNode("node");
        const auto transform = view.transform();
        const auto center = view.mapToScene(view.viewport()->rect().center());
        view.clearGraph("This chart no longer exists.");
        view.clearGraph("Laying out graph…");
        view.setGraph(graph(), "a.py/f");
        QCOMPARE(view.transform(), transform);
        QCOMPARE(view.selectedNode(), QString("node"));
        QVERIFY(QLineF(center, view.mapToScene(view.viewport()->rect().center())).length() < 4);
        // Another chart in between forgets it.
        view.clearGraph("Laying out graph…");
        view.setGraph(graph(), "a.py/g");
        view.clearGraph("This chart no longer exists.");
        view.setGraph(graph(), "a.py/f");
        QVERIFY(view.transform() != transform);
        QVERIFY(view.selectedNode().isEmpty());
    }
    void sourceHighlightIsReadOnlyAndBounded() {
        SourceView source;
        source.setPlainText("one\ntwo\nthree\n");
        QVERIFY(source.isReadOnly());
        source.highlightLines(2, 3);
        QCOMPARE(source.extraSelections().size(), 2);
        source.highlightLines(100, 200);
        QVERIFY(source.extraSelections().isEmpty());
        source.highlightLines(1, 1);
        QCOMPARE(source.extraSelections().size(), 1);
    }
    void callsPanelListsCallersAndCalleesAndOpensThem() {
        CallsPanel panel;
        panel.show();
        auto *tree = panel.findChild<QTreeWidget *>();
        const auto *message = panel.findChild<QLabel *>();
        QVERIFY(tree && message);
        panel.setLinks({{{0, "f"}, "f (a)"}, {{0, "<module>"}, "<module>"}}, {});
        QVERIFY(tree->isVisible());
        QVERIFY(!message->isVisible());
        QCOMPARE(tree->topLevelItemCount(), 2);
        const auto *callers = tree->topLevelItem(0);
        const auto *callees = tree->topLevelItem(1);
        QCOMPARE(callers->text(0), QString("Called by (2)"));
        QCOMPARE(callees->text(0), QString("Calls (0)"));
        QVERIFY(callers->isExpanded() && callees->isExpanded());
        QCOMPARE(callers->childCount(), 2);
        QCOMPARE(callers->child(0)->text(0), QString("f (a)"));
        QCOMPARE(callers->child(1)->text(0), QString("<module>"));
        QCOMPARE(callees->childCount(), 1);
        QCOMPARE(callees->child(0)->text(0), QString("None"));
        QVERIFY(!(callees->child(0)->flags() & Qt::ItemIsEnabled));

        QSignalSpy opened(&panel, &CallsPanel::chartActivated);
        tree->setFocus();
        tree->setCurrentItem(tree->topLevelItem(0));
        QTest::keyClick(tree, Qt::Key_Return);
        QVERIFY(opened.isEmpty());
        tree->setCurrentItem(callers->child(1));
        QVERIFY(opened.isEmpty());
        QTest::keyClick(tree, Qt::Key_Return);
        QCOMPARE(opened.size(), 1);
        QCOMPARE(opened[0][0].toInt(), 0);
        QCOMPARE(opened[0][1].toString(), QString("<module>"));
    }
    void callsPanelShowsMessagesInsteadOfAnEmptyTree() {
        CallsPanel panel;
        panel.show();
        const auto *tree = panel.findChild<QTreeWidget *>();
        const auto *message = panel.findChild<QLabel *>();
        panel.setLinks({{{1, "g"}, "g"}}, {{{1, "h"}, "h"}});
        panel.showMessage("Open a function");
        QVERIFY(!tree->isVisible());
        QVERIFY(message->isVisible());
        QCOMPARE(message->text(), QString("Open a function"));
        QCOMPARE(message->textFormat(), Qt::PlainText);
        QCOMPARE(tree->topLevelItemCount(), 0);
    }
    void callsPanelListsTheSelectedNodesCalls() {
        CallsPanel panel;
        auto *tree = panel.findChild<QTreeWidget *>();
        QSignalSpy opened(&panel, &CallsPanel::chartActivated);
        panel.setLinks({}, {});
        NodeDetails details;
        details.calls = {{"a.<b>g</b>", ChartRef(0, "<b>g</b>")}, {"b.h", std::nullopt}};
        details.unlinked = {"print(x)"};
        panel.setNode(details);
        QCOMPARE(tree->topLevelItemCount(), 3);
        const auto *node = tree->topLevelItem(0);
        QCOMPARE(node->text(0), QString("This node calls (3)"));
        QCOMPARE(node->child(0)->text(0), QStringLiteral(u"→ a.<b>g</b>"));
        QCOMPARE(node->child(1)->text(0), QStringLiteral(u"→ b.h"));
        QCOMPARE(node->child(2)->text(0), QString("print(x)"));
        QVERIFY(node->child(0)->flags() & Qt::ItemIsEnabled);
        QVERIFY(!(node->child(1)->flags() & Qt::ItemIsEnabled));
        QVERIFY(!(node->child(2)->flags() & Qt::ItemIsEnabled));
        emit tree->itemActivated(node->child(0), 0);
        emit tree->itemActivated(node->child(1), 0);
        QCOMPARE(opened.size(), 1);
        QCOMPARE(opened[0][0].toInt(), 0);
        QCOMPARE(opened[0][1].toString(), QString("<b>g</b>"));
        // A new selection replaces the group; one without calls has none.
        panel.setNode(details);
        QCOMPARE(tree->topLevelItemCount(), 3);
        panel.setNode({});
        QCOMPARE(tree->topLevelItemCount(), 2);
        panel.setNode(details);
        panel.setLinks({}, {});
        QCOMPARE(tree->topLevelItemCount(), 2);
        QCOMPARE(tree->topLevelItem(0)->text(0), QString("Called by (0)"));
    }
    void nodeSelectionEmitsIdentity() {
        GraphView view;
        view.setGraph(graph(), "chart");
        QSignalSpy spy(&view, &GraphView::nodeSelected);
        view.selectNode("node");
        QCOMPARE(spy.size(), 1);
        QCOMPARE(spy[0][0].toString(), QString("node"));
    }
};
QTEST_MAIN(WidgetsTest)
#include "test_widgets.moc"

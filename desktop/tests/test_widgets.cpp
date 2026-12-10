#include "callspanel.h"
#include "chartbrowser.h"
#include "graphview.h"
#include "sourceview.h"

#include <QBrush>
#include <QLabel>
#include <QLineEdit>
#include <QScrollBar>
#include <QSignalSpy>
#include <QStyle>
#include <QTextDocument>
#include <QTreeView>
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

// A workspace whose documents are only placeholders: the chart browser reads the entries.
static Workspace browserWorkspace(const QJsonArray &entries) {
    QJsonArray documents;
    for ([[maybe_unused]] const auto &entry : entries)
        documents.append(QJsonObject{{"source_text", ""},
                                     {"document", QJsonObject{{"schema_version", 3},
                                                              {"source", "/x.py"},
                                                              {"functions", QJsonArray{}}}}});
    Workspace workspace;
    if (QString error; !workspace.setSnapshot(
            {{"generation", 1}, {"entries", entries}, {"documents", documents}}, error))
        qFatal("%s", qPrintable(error));
    return workspace;
}

static QJsonObject browserEntry(const QString &key, const QString &source, int doc,
                                const QJsonArray &functions = {}) {
    return {{"key", key}, {"source", source}, {"doc", doc}, {"functions", functions}};
}

// The labels under parent in the browser's tree, in display order.
static QStringList labels(const QAbstractItemModel *model, const QModelIndex &parent = {}) {
    QStringList result;
    for (int row = 0; row < model->rowCount(parent); ++row)
        result.append(model->index(row, 0, parent).data().toString());
    return result;
}

static QModelIndex child(const QAbstractItemModel *model, const QModelIndex &parent,
                         const QString &label) {
    for (int row = 0; row < model->rowCount(parent); ++row) {
        if (model->index(row, 0, parent).data().toString() == label)
            return model->index(row, 0, parent);
    }
    return {};
}

// A tooltip as the tree shows plain text: escaped, so Qt never reads it as markup.
static QString plain(const QString &text) {
    return Qt::convertFromPlainText(text, Qt::WhiteSpaceNoWrap);
}

class WidgetsTest : public QObject {
    Q_OBJECT
private slots:
    void filteringDoesNotNavigateOrPreventExplicitSelection() {
        const QJsonArray functions{QJsonObject{{"qualname", "f"}}, QJsonObject{{"qualname", "g"}}};
        Workspace workspace;
        QString error;
        QVERIFY(workspace.setSnapshot(
            {{"generation", 1},
             {"entries",
              QJsonArray{QJsonObject{
                  {"source", "/a.py"}, {"key", "a"}, {"doc", 0}, {"functions", functions}}}},
             {"documents",
              QJsonArray{QJsonObject{{"source_text", ""},
                                     {"document", QJsonObject{{"schema_version", 3},
                                                              {"source", "/a.py"},
                                                              {"functions", functions}}}}}}},
            error));
        ChartBrowser browser;
        browser.setWorkspace(workspace);
        auto *search = browser.findChild<QLineEdit *>();
        auto *tree = browser.findChild<QTreeView *>();
        QSignalSpy charts(&browser, &ChartBrowser::chartSelected);
        QSignalSpy files(&browser, &ChartBrowser::fileSelected);
        browser.selectChart({});
        search->setText("f");
        QVERIFY(charts.isEmpty());
        QVERIFY(files.isEmpty());
        browser.selectChart({0, "f"});
        search->setText("g");
        QVERIFY(charts.isEmpty());
        QVERIFY(files.isEmpty());
        QVERIFY(!tree->currentIndex().isValid());
        const auto file = tree->model()->index(1, 0);
        const auto function = tree->model()->index(0, 0, file);
        QCOMPARE(function.data().toString(), QString("g"));
        tree->setCurrentIndex(function);
        QCOMPARE(charts.size(), 1);
        QCOMPARE(charts[0][1].toString(), QString("g"));
        search->clear();
        QCOMPARE(charts.size(), 1);
        QVERIFY(files.isEmpty());
        QCOMPARE(tree->currentIndex().data().toString(), QString("g"));
    }
    void foldersComeFromKeysAndFilesShowTheirSourceName() {
        ChartBrowser browser;
        browser.setWorkspace(browserWorkspace({
            browserEntry("top", "/src/top.py", 0),
            browserEntry("pkg/sub/io", "/src/pkg/sub/io.py", 1),
            browserEntry("pkg/app", "C:\\src\\pkg\\app.py", 2),
            browserEntry("other/x", "/src/other/x.py", 3),
        }));
        const auto *model = browser.findChild<QTreeView *>()->model();
        QCOMPARE(labels(model), QStringList({"Call graph", "pkg", "other", "top.py"}));
        const auto pkg = child(model, {}, "pkg");
        QCOMPARE(labels(model, pkg), QStringList({"sub", "app.py"}));
        QCOMPARE(labels(model, child(model, pkg, "sub")), QStringList({"io.py"}));
        QCOMPARE(child(model, pkg, "sub").data(Qt::ToolTipRole).toString(), plain("pkg/sub"));
    }
    void chartsAreSortedByLineWithTheModuleLast() {
        const auto span = [](const QString &name, int line) {
            return QJsonObject{{"qualname", name}, {"line", line}, {"end_line", line + 1}};
        };
        auto entry = browserEntry("a", "/a.py", 0, {span("late", 30), span("early", 2)});
        entry["has_module"] = true;
        entry["skipped"] = QJsonArray{
            QJsonObject{{"qualname", "broken"}, {"line", 10}, {"message", "invalid syntax"}}};
        auto empty = browserEntry("e", "/e.py", 1);
        empty["empty"] = true;
        ChartBrowser browser;
        browser.setWorkspace(browserWorkspace({entry, empty}));
        const auto *model = browser.findChild<QTreeView *>()->model();
        const auto file = child(model, {}, "a.py");
        QCOMPARE(labels(model, file),
                 QStringList({"early", "broken (skipped)", "late", "<module>"}));
        QCOMPARE(child(model, file, "broken (skipped)").data(Qt::ToolTipRole).toString(),
                 plain("invalid syntax"));
        const auto emptyFile = child(model, {}, "e.py");
        QVERIFY(emptyFile.data(Qt::ToolTipRole).toString().contains("/e.py"));
        QCOMPARE(emptyFile.data(Qt::ForegroundRole).value<QBrush>().color(),
                 browser.palette().color(QPalette::Disabled, QPalette::Text));
        QVERIFY(!file.data(Qt::ForegroundRole).isValid());
    }
    void collapsedFoldersAndFilesSurviveRefreshAndSearch() {
        const QJsonArray functions{QJsonObject{{"qualname", "f"}, {"line", 1}}};
        const QJsonArray entries{browserEntry("pkg/a", "/pkg/a.py", 0, functions),
                                 browserEntry("pkg/b", "/pkg/b.py", 1, functions),
                                 browserEntry("c", "/c.py", 2, functions)};
        ChartBrowser browser;
        browser.show();
        browser.setWorkspace(browserWorkspace(entries));
        auto *tree = browser.findChild<QTreeView *>();
        auto *search = browser.findChild<QLineEdit *>();
        const auto *model = tree->model();
        const auto pkg = [&] { return child(model, {}, "pkg"); };
        const auto c = [&] { return child(model, {}, "c.py"); };
        const auto b = [&] { return child(model, pkg(), "b.py"); };
        QVERIFY(tree->isExpanded(pkg()) && tree->isExpanded(c()) && tree->isExpanded(b()));
        tree->collapse(pkg());
        tree->collapse(c());
        tree->collapse(b());

        browser.setWorkspace(browserWorkspace(entries));
        QVERIFY(!tree->isExpanded(pkg()));
        QVERIFY(!tree->isExpanded(c()));
        QVERIFY(!tree->isExpanded(b()));
        QVERIFY(tree->isExpanded(child(model, pkg(), "a.py")));

        // A search shows every match; clearing it brings back what was collapsed.
        search->setText("f");
        QVERIFY(tree->isExpanded(pkg()) && tree->isExpanded(c()) && tree->isExpanded(b()));
        search->clear();
        QVERIFY(!tree->isExpanded(pkg()));
        QVERIFY(!tree->isExpanded(c()));
        QVERIFY(!tree->isExpanded(b()));

        tree->expand(pkg());
        browser.setWorkspace(browserWorkspace(entries));
        QVERIFY(tree->isExpanded(pkg()));
        QVERIFY(!tree->isExpanded(b()));
    }
    void programmaticSelectionFindsNestedChartsAndFiles() {
        const QJsonArray functions{QJsonObject{{"qualname", "f"}, {"line", 1}}};
        auto nested = browserEntry("pkg/sub/a", "/pkg/sub/a.py", 0, functions);
        nested["skipped"] =
            QJsonArray{QJsonObject{{"qualname", "bad"}, {"line", 5}, {"message", "x"}}};
        ChartBrowser browser;
        browser.setWorkspace(browserWorkspace({nested}));
        const auto *tree = browser.findChild<QTreeView *>();
        QSignalSpy charts(&browser, &ChartBrowser::chartSelected);
        QSignalSpy files(&browser, &ChartBrowser::fileSelected);
        browser.selectChart({0, "f"});
        QCOMPARE(tree->currentIndex().data().toString(), QString("f"));
        QCOMPARE(tree->currentIndex().parent().data().toString(), QString("a.py"));
        browser.selectFile({"/pkg/sub/a.py", "bad"});
        QCOMPARE(tree->currentIndex().data().toString(), QString("bad (skipped)"));
        browser.selectFile({"/pkg/sub/a.py", {}});
        QCOMPARE(tree->currentIndex().data().toString(), QString("a.py"));
        QVERIFY(charts.isEmpty());
        QVERIFY(files.isEmpty());
    }
    void selectingAChartKeepsItsCollapsedFolderCollapsed() {
        const QJsonArray functions{QJsonObject{{"qualname", "f"}, {"line", 1}}};
        const QJsonArray entries{browserEntry("pkg/a", "/pkg/a.py", 0, functions)};
        ChartBrowser browser;
        browser.show();
        browser.setWorkspace(browserWorkspace(entries));
        auto *tree = browser.findChild<QTreeView *>();
        const auto pkg = [tree] { return child(tree->model(), {}, "pkg"); };
        tree->collapse(pkg());
        // As after every refresh: the tree is rebuilt, then the open chart is selected again.
        for (int refresh = 0; refresh < 2; ++refresh) {
            browser.setWorkspace(browserWorkspace(entries));
            browser.selectChart({0, "f"});
            QVERIFY(!tree->isExpanded(pkg()));
            QCOMPARE(tree->currentIndex().data().toString(), QString("f"));
        }
    }
    void collapsedRowsAreForgottenWhenTheyLeaveTheWorkspace() {
        const QJsonArray functions{QJsonObject{{"qualname", "f"}, {"line", 1}}};
        const QJsonArray entries{browserEntry("src/a", "/one/src/a.py", 0, functions)};
        ChartBrowser browser;
        browser.show();
        browser.setWorkspace(browserWorkspace(entries));
        auto *tree = browser.findChild<QTreeView *>();
        tree->collapse(child(tree->model(), {}, "src"));
        // Opening other paths starts from an empty workspace.
        browser.setWorkspace(Workspace{});
        browser.setWorkspace(
            browserWorkspace({browserEntry("src/b", "/two/src/b.py", 0, functions)}));
        QVERIFY(tree->isExpanded(child(tree->model(), {}, "src")));
    }
    void filesThatFailedToReadShowTheirError() {
        auto failed = browserEntry("bad", "/bad.py", 0);
        failed["doc"] = QJsonValue::Null;
        failed["error"] = "cannot decode";
        ChartBrowser browser;
        browser.setWorkspace(browserWorkspace({failed}));
        const auto file = child(browser.findChild<QTreeView *>()->model(), {}, "bad.py");
        QCOMPARE(file.data(Qt::ToolTipRole).toString(), plain("/bad.py\ncannot decode"));
        const auto image = [](const QIcon &icon) { return icon.pixmap(16, 16).toImage(); };
        QCOMPARE(image(file.data(Qt::DecorationRole).value<QIcon>()),
                 image(browser.style()->standardIcon(QStyle::SP_MessageBoxWarning)));
    }
    void tooltipsNeverRenderSourceTextAsMarkup() {
        auto entry = browserEntry("<b>x/m", "/<b>x/m.py", 0);
        entry["skipped"] =
            QJsonArray{QJsonObject{{"qualname", "f"}, {"line", 1}, {"message", "<i>bad syntax"}}};
        ChartBrowser browser;
        browser.setWorkspace(browserWorkspace({entry}));
        const auto *model = browser.findChild<QTreeView *>()->model();
        const auto folder = child(model, {}, "<b>x");
        const auto file = child(model, folder, "m.py");
        for (const auto &index : {folder, file, child(model, file, "f (skipped)")}) {
            const auto tooltip = index.data(Qt::ToolTipRole).toString();
            QVERIFY2(!tooltip.contains("<b>") && !tooltip.contains("<i>"), qPrintable(tooltip));
        }
        QCOMPARE(file.data(Qt::ToolTipRole).toString(), plain("/<b>x/m.py"));
    }
    void whitespaceSearchKeepsCollapsedRows() {
        const QJsonArray functions{QJsonObject{{"qualname", "f"}, {"line", 1}}};
        ChartBrowser browser;
        browser.show();
        browser.setWorkspace(browserWorkspace({browserEntry("pkg/a", "/pkg/a.py", 0, functions)}));
        auto *tree = browser.findChild<QTreeView *>();
        const auto pkg = [tree] { return child(tree->model(), {}, "pkg"); };
        tree->collapse(pkg());
        browser.findChild<QLineEdit *>()->setText("   ");
        QVERIFY(!tree->isExpanded(pkg()));
        tree->expand(pkg());
        browser.findChild<QLineEdit *>()->clear();
        QVERIFY(tree->isExpanded(pkg()));
    }
    void filesWithTheSameSourceCollapseSeparately() {
        ChartBrowser browser;
        browser.show();
        const QJsonArray functions{QJsonObject{{"qualname", "f"}, {"line", 1}}};
        const QJsonArray entries{browserEntry("one/m", "/m.py", 0, functions),
                                 browserEntry("two/m", "/m.py", 1, functions)};
        browser.setWorkspace(browserWorkspace(entries));
        auto *tree = browser.findChild<QTreeView *>();
        const auto file = [tree](const QString &folder) {
            const auto *model = tree->model();
            return child(model, child(model, {}, folder), "m.py");
        };
        tree->collapse(file("one"));
        browser.setWorkspace(browserWorkspace(entries));
        QVERIFY(!tree->isExpanded(file("one")));
        QVERIFY(tree->isExpanded(file("two")));
    }
    void extensionlessFilesHaveNoTrailingDot() {
        Workspace workspace;
        QString error;
        QVERIFY(workspace.setSnapshot(
            {{"generation", 1},
             {"entries",
              QJsonArray{
                  QJsonObject{{"source", "/Makefile"}, {"key", "Makefile"}, {"doc", 0}},
                  QJsonObject{{"source", "/a.py"}, {"key", "a"}, {"doc", 1}},
              }},
             {"documents",
              QJsonArray{QJsonObject{{"source_text", ""},
                                     {"document", QJsonObject{{"schema_version", 3},
                                                              {"source", "/Makefile"},
                                                              {"functions", QJsonArray{}}}}},
                         QJsonObject{{"source_text", ""},
                                     {"document", QJsonObject{{"schema_version", 3},
                                                              {"source", "/a.py"},
                                                              {"functions", QJsonArray{}}}}}}}},
            error));
        ChartBrowser browser;
        browser.setWorkspace(workspace);
        const auto *model = browser.findChild<QTreeView *>()->model();
        QCOMPARE(model->index(1, 0).data().toString(), QString("Makefile"));
        QCOMPARE(model->index(2, 0).data().toString(), QString("a.py"));
    }
    void programmaticSelectionScrollsTreeWithoutNavigating() {
        QJsonArray functions;
        for (int i = 0; i < 200; ++i)
            functions.append(QJsonObject{{"qualname", QString("f%1").arg(i)}});
        Workspace workspace;
        QString error;
        QVERIFY(workspace.setSnapshot(
            {{"generation", 1},
             {"entries",
              QJsonArray{QJsonObject{
                  {"source", "/a.py"}, {"key", "a"}, {"doc", 0}, {"functions", functions}}}},
             {"documents",
              QJsonArray{QJsonObject{{"source_text", ""},
                                     {"document", QJsonObject{{"schema_version", 3},
                                                              {"source", "/a.py"},
                                                              {"functions", functions}}}}}}},
            error));
        ChartBrowser browser;
        browser.resize(250, 200);
        browser.setWorkspace(workspace);
        browser.show();
        const auto *tree = browser.findChild<QTreeView *>();
        QSignalSpy charts(&browser, &ChartBrowser::chartSelected);
        QSignalSpy files(&browser, &ChartBrowser::fileSelected);
        QSignalSpy current(tree->selectionModel(), &QItemSelectionModel::currentChanged);
        browser.selectChart({0, "f199"});
        QCOMPARE(tree->currentIndex().data().toString(), QString("f199"));
        QVERIFY(current.size() >= 1);
        QVERIFY(tree->viewport()->rect().intersects(tree->visualRect(tree->currentIndex())));
        browser.selectFile({"/a.py", {}});
        QCOMPARE(tree->currentIndex().data().toString(), QString("a.py"));
        QVERIFY(tree->viewport()->rect().intersects(tree->visualRect(tree->currentIndex())));
        QVERIFY(charts.isEmpty());
        QVERIFY(files.isEmpty());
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

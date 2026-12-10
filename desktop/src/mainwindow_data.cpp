#include "mainwindow.h"

#include "callspanel.h"
#include "chartbrowser.h"
#include "graphview.h"
#include "sourceview.h"

#include <QAction>
#include <QDockWidget>
#include <QFileInfo>
#include <QLabel>
#include <QPlainTextEdit>

#include <utility>

namespace flowcharts {

void MainWindow::openPaths(const QStringList &paths) {
    QStringList absolutePaths;
    for (const auto &path : paths)
        absolutePaths.append(QFileInfo(path).absoluteFilePath());
    m_paths = absolutePaths;
    m_workspace = Workspace{};
    m_browser->setWorkspace(m_workspace);
    m_calls->showMessage({});
    m_source->clear();
    m_diagnostics->clear();
    m_graph->clearGraph("Analysing source files…");
    m_graph->forgetView(); // a new workspace starts with fitted charts
    m_history.refs.clear();
    m_history.index = -1;
    m_history.outside = false;
    m_hasChart = false;
    m_pendingLine = 0;
    m_file.reset();
    m_requests.graph = -1;
    m_requests.refresh = -1;
    m_requests.refreshError.clear();
    m_history.updateActions();
    m_requests.open = m_engine.request("open", m_chartOptions.settings.openParams(m_paths));
}

void MainWindow::reopen() {
    if (m_paths.isEmpty())
        return;
    // The workspace and history stay: applySnapshot() finds the shown chart again by file and
    // name, as after a refresh. Answers to the previous workspace's requests are ignored.
    m_requests.graph = -1;
    m_requests.refresh = -1;
    m_requests.refreshError.clear();
    m_requests.open = m_engine.request("open", m_chartOptions.settings.openParams(m_paths));
}

void MainWindow::acceptResult(qint64 id, const QString &method, const QJsonObject &result) {
    if (m_requests.stale(id, method))
        return;
    if (method == "open") {
        m_chartOptions.applied = m_chartOptions.settings; // stale opens were ignored above
        applySnapshot(result["snapshot"].toObject());
    } else if (method == "refresh") {
        m_requests.refreshError.clear();
        if (result["changed"].toBool())
            applySnapshot(result["snapshot"].toObject());
    } else if (method == "graph") {
        acceptGraph(result);
    }
}

void MainWindow::acceptGraph(const QJsonObject &result) {
    if (result["generation"].toInt() != m_workspace.generation())
        return;
    GraphLayout graph;
    if (QString error; !parseLayout(result["layout"].toObject(), graph, error)) {
        m_graph->clearGraph(error);
        reportError(error);
        return;
    }
    for (auto &node : graph.nodes)
        node.tooltip = m_workspace.nodeTooltip(m_current, node.id);
    markCalls(graph, m_workspace.nodesWithCalls(m_current));
    m_graph->setGraph(graph, m_workspace.key(m_current));
    if (m_pendingLine > 0)
        m_graph->selectNode(m_workspace.nodeForLine(m_current, std::exchange(m_pendingLine, 0)));
}

namespace {

// The chart of a file by name; an empty source stands for the call graph.
std::optional<ChartRef> findView(const Workspace &workspace, const QString &source,
                                 const QString &qualname) {
    if (source.isEmpty())
        return ChartRef{};
    return workspace.findChart(source, qualname);
}

} // namespace

void MainWindow::applySnapshot(const QJsonObject &snapshot) {
    const auto previousSource = m_workspace.sourcePath(m_current.document);
    const auto previousName = m_current.qualname;
    // History refers to document indexes. Remap it through stable file/chart identities.
    QVector<QPair<QString, QString>> history;
    for (const auto &ref : m_history.refs)
        history.append({m_workspace.sourcePath(ref.document), ref.qualname});
    if (QString error; !m_workspace.setSnapshot(snapshot, error)) {
        reportError(error);
        return;
    }
    m_browser->setWorkspace(m_workspace);
    const auto diagnostics = m_workspace.diagnostics();
    m_diagnostics->setPlainText(diagnostics.join('\n'));
    m_diagnosticsDock->setVisible(!diagnostics.isEmpty());
    remapHistory(history);
    restoreView(previousSource, previousName);
}

void MainWindow::remapHistory(const QVector<QPair<QString, QString>> &history) {
    const int oldIndex = m_history.index;
    m_history.refs.clear();
    m_history.index = -1;
    for (int i = 0; i < history.size(); ++i) {
        const auto ref = findView(m_workspace, history[i].first, history[i].second);
        if (!ref)
            continue;
        m_history.refs.append(*ref);
        if (i <= oldIndex)
            m_history.index = m_history.refs.size() - 1;
    }
    m_history.updateActions();
}

void MainWindow::restoreView(const QString &previousSource, const QString &previousName) {
    // A chart that was gone or skipped is shown again once it can be drawn; one that left
    // shows a notice in its place.
    const auto source = m_file ? m_file->source : previousSource;
    const auto name = m_file ? m_file->qualname : previousName;
    const auto ref = findView(m_workspace, source, name);
    if (!ref) {
        showFile(m_file.value_or(FileRef{source, name}));
        return;
    }
    if (m_file)
        m_history.enter(*ref);
    showChart(*ref, m_history.refs.isEmpty());
    if (m_current.document < 0)
        setWindowTitle("Call graph — Flowcharts");
}

void MainWindow::showChart(const ChartRef &ref, bool record) {
    if (m_workspace.generation() == 0)
        return;
    if (ref.document >= 0 && m_workspace.chart(ref).isEmpty())
        return;
    const bool same = m_hasChart && m_graph->chartKey() == m_workspace.key(ref);
    m_pendingLine = 0;
    m_current = ref;
    m_file.reset();
    m_hasChart = true;
    m_browser->selectChart(ref);
    m_history.outside = false;
    if (record && (m_history.index < 0 || !(m_history.refs[m_history.index] == ref))) {
        m_history.refs.resize(m_history.index + 1);
        m_history.refs.append(ref);
        m_history.index = m_history.refs.size() - 1;
    }
    m_history.updateActions();
    m_selection->clear();
    showCalls();
    if (ref.document < 0) {
        m_source->clear();
        setWindowTitle("Call graph — Flowcharts");
    } else {
        if (const auto text = m_workspace.sourceText(ref.document); m_source->toPlainText() != text)
            m_source->setPlainText(text);
        m_source->highlightLines(0, 0);
        setWindowTitle(ref.qualname + " — " + m_workspace.sourcePath(ref.document) +
                       " — Flowcharts");
    }
    if (!same)
        m_graph->clearGraph("Laying out graph…");
    QJsonObject params{
        {"generation", m_workspace.generation()},
        {"document", ref.document < 0 ? QJsonValue::Null : QJsonValue(ref.document)}};
    if (ref.document >= 0)
        params["qualname"] = ref.qualname;
    m_requests.graph = m_engine.request("graph", params);
}

void MainWindow::showFile(FileRef ref) {
    m_file = ref;
    m_hasChart = false;
    m_pendingLine = 0;
    m_requests.graph = -1;
    m_history.outside = true;
    m_history.updateActions();
    const auto view = m_workspace.fileView(ref).value_or(
        FileView{-1, "Source file is no longer in the workspace", 0});
    m_browser->selectFile(ref);
    m_graph->clearGraph(view.message.isEmpty() ? "Choose a function or the module chart"
                                               : view.message);
    m_source->setPlainText(m_workspace.sourceText(view.document));
    m_source->highlightLines(view.line, view.line);
    m_selection->clear();
    showCalls();
    setWindowTitle(ref.source + " — Flowcharts");
}

void MainWindow::selectNode(const QString &id) {
    if (!m_hasChart)
        return;
    const auto location = m_workspace.node(m_current, id)["location"].toObject();
    m_source->highlightLines(location["line"].toInt(), location["end_line"].toInt());
    const auto details = m_workspace.nodeDetails(m_current, id);
    if (m_current.document >= 0)
        m_calls->setNode(details);
    if (id.isEmpty()) {
        m_selection->clear();
        return;
    }
    QString text = m_workspace.nodeTitle(m_current, id);
    if (!details.lines.isEmpty())
        text += " · " + details.lines;
    if (m_workspace.target(m_current, id))
        text += " · Double-click to open";
    m_selection->setText(text);
}

void MainWindow::showCalls() {
    if (!m_hasChart || m_current.document < 0)
        m_calls->showMessage("Open a function chart to see what calls it and what it calls.");
    else
        m_calls->setLinks(m_workspace.callers(m_current), m_workspace.callees(m_current));
}

int MainWindow::shownDocument() const {
    if (m_hasChart)
        return m_current.document;
    return m_file ? m_workspace.fileView(*m_file).value_or(FileView{}).document : -1;
}

void MainWindow::openLine(int line) {
    const int document = shownDocument();
    if (document < 0)
        return; // The call graph, or a file that could not be read: no source lines.
    if (m_hasChart) {
        if (const auto id = m_workspace.nodeForLine(m_current, line); !id.isEmpty()) {
            // Until the shown chart is drawn, remember the line to select.
            if (m_graph->chartKey() != m_workspace.key(m_current))
                m_pendingLine = line;
            else
                m_graph->selectNode(id);
            return;
        }
    }
    // A chart's start node spans all of it, so the target is never the chart shown.
    const auto target = m_workspace.chartForLine(document, line);
    if (!target) {
        m_pendingLine = 0;
        m_graph->selectNode({});
        return;
    }
    showChart(*target);
    m_pendingLine = line;
}

void MainWindow::navigate(int delta) {
    const int next = m_history.target(delta);
    if (next < 0 || next >= m_history.refs.size())
        return;
    m_history.index = next;
    showChart(m_history.refs[next], false);
}

} // namespace flowcharts

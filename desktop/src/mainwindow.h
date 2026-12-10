#pragma once

#include "chartsettings.h"
#include "engineclient.h"
#include "workspace.h"

#include <QMainWindow>

class QAction;
class QDockWidget;
class QLabel;
class QMenu;
class QPlainTextEdit;

namespace flowcharts {

class CallsPanel;
class ChartBrowser;
class GraphView;
class SourceView;

class MainWindow : public QMainWindow {
    Q_OBJECT
public:
    MainWindow(const QString &engine, const QStringList &arguments,
               const QString &workingDirectory = {}, QWidget *parent = nullptr);
    void openPaths(const QStringList &paths);
    // Replaces the chart settings; an open workspace is analysed again with them.
    void setChartSettings(const ChartSettings &settings);
    const ChartSettings &chartSettings() const { return m_chartOptions.settings; }

private:
    void buildActions();
    void buildChartOptionsMenu(QMenu *view);
    QAction *addChartOption(QMenu *menu, const QString &name, const QString &text,
                            bool ChartSettings::*field);
    void askMaxLabel();
    // Analyses the open paths again with the current settings, keeping the view.
    void reopen();
    void openFailed();
    void connectViews();
    void connectEngine();
    void engineFailed(qint64 id, const QString &method, const QString &message);
    void restartEngine();
    void acceptResult(qint64 id, const QString &method, const QJsonObject &result);
    void acceptGraph(const QJsonObject &result);
    void applySnapshot(const QJsonObject &snapshot);
    void showChart(const ChartRef &ref, bool record = true);
    void showFile(FileRef ref);
    void selectNode(const QString &id);
    void openLine(int line);
    int shownDocument() const;
    void showCalls();
    void navigate(int delta);
    void reportError(const QString &message);

    EngineClient m_engine;
    struct EngineCommand {
        QString program;
        QStringList arguments;
        QString workingDirectory;
    };
    EngineCommand m_command;
    QStringList m_paths;
    // The settings sent with "open", and the View menu actions that show them.
    struct ChartOptions {
        ChartSettings settings; // as last requested
        ChartSettings applied;  // of the snapshot on screen
        QAction *variables = nullptr;
        QAction *parameters = nullptr;
        QAction *returns = nullptr;
        QAction *moduleChart = nullptr;
        QAction *maxLabel = nullptr;
        void syncActions() const;
        // Goes back to the settings on screen; false if they are the ones requested.
        bool restoreApplied();
    };
    ChartOptions m_chartOptions;
    Workspace m_workspace;
    ChartRef m_current;
    std::optional<FileRef> m_file;
    bool m_hasChart = false;
    // A source line clicked outside the shown chart; its node is selected once the chart
    // it opened is drawn. 0 when there is none.
    int m_pendingLine = 0;
    // The latest request of each kind; answers to older ones are ignored.
    struct Requests {
        qint64 open = -1;
        qint64 graph = -1;
        qint64 refresh = -1;
        QString refreshError; // Reported once until a refresh succeeds or another error occurs.
        // Whether id answers an older request of a tracked method than the latest one.
        bool stale(qint64 id, const QString &method) const {
            return (method == "open" && id != open) || (method == "graph" && id != graph) ||
                   (method == "refresh" && id != refresh);
        }
    };
    Requests m_requests;
    struct History {
        QVector<ChartRef> refs;
        int index = -1;
        QAction *back = nullptr;
        QAction *forward = nullptr;
        void updateActions() const {
            back->setEnabled(index > 0);
            forward->setEnabled(index + 1 < refs.size());
        }
    };
    History m_history;
    ChartBrowser *m_browser;
    CallsPanel *m_calls;
    GraphView *m_graph;
    SourceView *m_source;
    QPlainTextEdit *m_diagnostics;
    QDockWidget *m_sourceDock;
    QDockWidget *m_diagnosticsDock;
    QLabel *m_status;
    QLabel *m_selection;
};

} // namespace flowcharts

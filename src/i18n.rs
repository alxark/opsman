use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Ru,
    En,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text(&'static str, &'static str);

impl Language {
    pub fn bytes(self, bytes: u64) -> String {
        match bytes {
            0..1024 => format!("{bytes} {}", self.get(BYTES)),
            1024..1_048_576 => format!("{:.1} {}", bytes as f64 / 1024., self.get(KIB)),
            1_048_576..1_073_741_824 => {
                format!("{:.2} {}", bytes as f64 / 1_048_576., self.get(MIB))
            }
            _ => format!("{:.2} {}", bytes as f64 / 1_073_741_824., self.get(GIB)),
        }
    }

    pub fn get(self, text: Text) -> &'static str {
        match self {
            Self::Ru => text.0,
            Self::En => text.1,
        }
    }
}

pub const QUIT: Text = Text("Завершить Opsman", "Quit Opsman");
pub const FILE: Text = Text("Файл", "File");
pub const CLOSE: Text = Text("Закрыть окно", "Close Window");
pub const VIEW: Text = Text("Вид", "View");
pub const THEME: Text = Text("Тема", "Theme");
pub const LIGHT: Text = Text("Светлая", "Light");
pub const DARK: Text = Text("Тёмная", "Dark");
pub const LANGUAGE: Text = Text("Язык", "Language");
pub const LAYOUT: Text = Text("Компоновка", "Layout");
pub const TABS: Text = Text("Вкладки", "Tabs");
pub const CLOSE_TAB: Text = Text("Закрыть вкладку", "Close tab");
pub const REFRESH: Text = Text("Обновить", "Refresh");
pub const TOOLBAR: Text = Text("Панель инструментов", "Toolbar");
pub const VERTICAL: Text = Text("Вертикальная", "Vertical");
pub const HORIZONTAL: Text = Text("Горизонтальная", "Horizontal");
pub const DETAILS: Text = Text("Сведения", "Details");
pub const CLOSE_DETAILS: Text = Text("Закрыть сведения", "Close details");
pub const HELP: Text = Text("Справка", "Help");
pub const HELP_TITLE: Text = Text("Справка Opsman", "Opsman Help");
pub const HELP_BODY: Text = Text(
    "Нажмите на имя кластера, чтобы открыть обзор, или на стрелку, чтобы раскрыть дерево. Для каждого подключения и типа ресурса открывается своя вкладка. \
     В меню «Вид → Вкладки» выберите расположение вкладок. Кнопка «Обновить» обновляет только активную вкладку. \
     Если подключиться не удалось, сверните и снова раскройте подключение.\n\n\
     Выберите ноду, чтобы открыть сведения. В меню «Вид → Компоновка» выберите вертикальную компоновку для панели справа или горизонтальную для панели снизу.\n\n\
     Workloads загружает до 100 объектов. Выберите неймспейсы над таблицей и нажмите «Применить». Поиск по регулярному выражению сужает список вариантов. \
     Статистика учитывает только видимые строки. «Показать ещё» увеличивает лимит на 100. Нажмите на строку, чтобы увидеть подробности.\n\n\
     Нажмите «YAML ↗» в сведениях о ресурсе, чтобы открыть его актуальное определение только для чтения. Выделите текст и нажмите ⌘C, чтобы скопировать его.\n\n\
     В карточке пода нажмите «Логи». Можно выбрать все контейнеры или отметить нужные. Вкладка показывает последние 100 строк каждого контейнера и новые сообщения. В общем потоке строки подписаны именем контейнера.\n\n\
     Счётчики логов учитывают все сообщения с начала загрузки. Регулярное выражение фильтрует строки в буфере (до 5000 строк или 4 МиБ) и новые сообщения. Включите «Переносить строки», чтобы видеть длинные сообщения по ширине вкладки.\n\n\
     Под заголовками столбцов можно ввести регулярное выражение, IP-адрес или подсеть CIDR, отметить несколько значений или выбрать две даты в календаре. Обе даты включены в диапазон (UTC).\n\n\
     Чтобы изменить размер панели или столбца, перетащите разделитель мышью или выберите его клавишей Tab и используйте стрелки. Для нижней панели сведений используйте ↑ и ↓.",
    "Click a cluster name for its overview or the arrow to expand the tree. Each connection and resource type opens in its own tab. \
     Use View → Tabs to position tabs. Refresh reloads only the active tab. Collapse and reopen to retry a failed connection.\n\n\
     Select a node to open its details. Under View → Layout, choose Vertical for a pane on the right or Horizontal for a pane below.\n\n\
     Workloads loads up to 100 items. Select namespaces above the table and click Apply. Regex search narrows the available choices. \
     Statistics reflect only visible rows. Show more increases the limit by 100. Select a row to see its details.\n\n\
     Choose YAML ↗ in resource details to view the current definition in a read-only tab. Select text and press ⌘C to copy it.\n\n\
     Choose Logs in pod details, then select specific containers or all containers. The tab follows each stream from its last 100 lines. Merged lines are prefixed with the container name.\n\n\
     Log totals count all messages since loading started. The regex filters buffered lines (up to 5,000 lines or 4 MiB) and incoming messages. Enable Wrap lines to fit long messages to the tab width.\n\n\
     Below the column headers, enter a regex, IP address or CIDR, select one or more values, or pick two dates. Both dates are included (UTC).\n\n\
     To resize a panel or column, drag its divider or press Tab to focus it and use the arrow keys. Use ↑ and ↓ for the bottom details pane.",
);
pub const LOAD_SETTINGS: Text = Text(
    "Не удалось загрузить настройки. Используются настройки по умолчанию.",
    "Could not load settings. Using defaults.",
);
pub const UNSAVED: Text = Text(
    "Настройка применена, но не сохранена",
    "Setting applied but not saved",
);
pub const CHECK_CONFIG: Text = Text(
    "Проверьте YAML и параметры appearance: theme (light, dark), language (ru, en), layout и tabs (vertical, horizontal).",
    "Check the YAML and appearance settings: theme (light, dark), language (ru, en), layout and tabs (vertical, horizontal).",
);
pub const WRITE_FAILED: Text = Text(
    "Проверьте доступ к файлу настроек.",
    "Check access to the settings file.",
);
pub const CONNECTIONS: Text = Text("Подключения", "Connections");
pub const PANEL_WIDTH: Text = Text("Ширина панели подключений", "Connections panel width");
pub const TABS_WIDTH: Text = Text("Ширина панели вкладок", "Tabs panel width");
pub const COLUMN_WIDTH: Text = Text("Ширина столбца", "Column width");
pub const DETAILS_SIZE: Text = Text("Размер панели сведений", "Details pane size");
pub const REGEX_HINT: Text = Text("Регулярное выражение", "Regular expression");
pub const IP_HINT: Text = Text("IP или CIDR", "IP or CIDR");
pub const INVALID_REGEX: Text = Text(
    "Некорректное регулярное выражение",
    "Invalid regular expression",
);
pub const INVALID_IP: Text = Text("Проверьте IP-адрес или CIDR", "Invalid IP address or CIDR");
pub const ALL: Text = Text("Все", "All");
pub const RANGE: Text = Text("Диапазон дат", "Date range");
pub const START_DATE: Text = Text("Выберите начальную дату", "Choose start date");
pub const END_DATE: Text = Text("Выберите конечную дату", "Choose end date");
pub const PREV_YEAR: Text = Text("Предыдущий год", "Previous year");
pub const NEXT_YEAR: Text = Text("Следующий год", "Next year");
pub const PREV_MONTH: Text = Text("Предыдущий месяц", "Previous month");
pub const NEXT_MONTH: Text = Text("Следующий месяц", "Next month");
pub const WEEKDAYS: Text = Text("Пн Вт Ср Чт Пт Сб Вс", "Mo Tu We Th Fr Sa Su");
pub const RESET: Text = Text("Сбросить", "Reset");
pub const RESET_FILTERS: Text = Text("Сбросить фильтры", "Reset filters");
pub const NO_MATCHES: Text = Text("Нет совпадений", "No matches");
pub const NO_CONNECTIONS: Text = Text("Нет доступных подключений.", "No connections available.");
pub const DISCOVERY_FAILED: Text = Text(
    "Не удалось загрузить подключения.",
    "Could not load connections.",
);
pub const CONNECTING: Text = Text("Подключение…", "Connecting…");
pub const CONNECTED: Text = Text("Подключено", "Connected");
pub const CONNECT_FAILED: Text = Text("Не удалось подключиться.", "Could not connect.");
pub const RETRY: Text = Text(
    "Сверните и раскройте для повтора.",
    "Collapse and reopen to retry.",
);
pub const SELECT_RESOURCE: Text = Text(
    "Выберите кластер для обзора или раскройте дерево ресурсов.",
    "Select a cluster for an overview or expand its resource tree.",
);
pub const LOADING: Text = Text("Загрузка…", "Loading…");
pub const EMPTY: Text = Text("Список пуст.", "No resources found.");
pub const LIST_FAILED: Text = Text("Не удалось загрузить список.", "Could not load the list.");
pub const STATUS_BAR: Text = Text("Строка состояния", "Status bar");
pub const ACTIONS: Text = Text("Действия", "Actions");
pub const LOGS: Text = Text("Логи", "Logs");
pub const OPEN_YAML: Text = Text("Открыть YAML в новой вкладке", "Open YAML in a new tab");
pub const YAML_FAILED: Text = Text("Не удалось сформировать YAML.", "Could not render YAML.");
pub const RESOURCE_GONE: Text = Text("Ресурс не найден.", "Resource not found.");
pub const ALL_CONTAINERS: Text = Text("Все контейнеры", "All containers");
pub const OPEN_SELECTED: Text = Text("Открыть выбранные", "Open selected");
pub const LOG_WAITING: Text = Text("Ожидание логов…", "Waiting for logs…");
pub const LOG_LIVE: Text = Text("Поток активен", "Streaming");
pub const LOG_RECONNECTING: Text = Text("Переподключение…", "Reconnecting…");
pub const LOG_RECONNECTS: Text = Text("Попытки переподключения", "Reconnect attempts");
pub const LOG_LOADED: Text = Text("Загружено без потока", "Loaded · static");
pub const LOG_ERROR: Text = Text("Ошибка", "Error");
pub const LOG_RECEIVED: Text = Text("Получено", "Received");
pub const LOG_FILTER: Text = Text("Фильтр логов", "Log filter");
pub const WRAP_LINES: Text = Text("Переносить строки", "Wrap lines");
pub const LOG_SCROLL: Text = Text("Прокрутка логов по горизонтали", "Horizontal log scroll");
pub const LOG_VISIBLE: Text = Text("Видно в буфере", "Visible in buffer");
pub const LOG_LINES: Text = Text("Строк", "Lines");
pub const LOG_LAST: Text = Text("Последнее сообщение", "Last message");
pub const SECONDS_AGO: Text = Text("с назад", "s ago");
pub const BYTES: Text = Text("Б", "B");
pub const KIB: Text = Text("КиБ", "KiB");
pub const LOG_ENDED: Text = Text("Поток завершён", "Stream ended");
pub const POD_LOG_FORBIDDEN: Text = Text(
    "Для просмотра логов требуется право get на pods/log.",
    "Viewing logs requires get permission on pods/log.",
);
pub const LOG_FAILED: Text = Text(
    "Не удалось прочитать поток логов.",
    "Could not read the log stream.",
);
pub const ACTIVE_REQUESTS: Text = Text("Активные запросы API", "Active API requests");
pub const API_TRAFFIC: Text = Text("API · с запуска Opsman", "API · since Opsman started");
pub const COMPLETED_REQUESTS: Text = Text("Выполненные запросы API", "Completed API requests");
pub const ACCOUNT: Text = Text("Подключение", "Connection");
pub const REQUESTS: Text = Text("Запросы", "Requests");
pub const RECEIVED: Text = Text("Получено", "Received");
pub const SENT: Text = Text("Отправлено", "Sent");
pub const SECONDS: Text = Text("с", "s");
pub const ACTIVE: Text = Text("Активных подключений", "Active connections");
pub const MEMORY: Text = Text("Память Opsman", "Opsman memory");
pub const MIB: Text = Text("МиБ", "MiB");
pub const GIB: Text = Text("ГиБ", "GiB");

pub const NODES: Text = Text("Ноды", "Nodes");
pub const OVERVIEW: Text = Text("Обзор", "Overview");
pub const CLUSTER: Text = Text("Кластер", "Cluster");
pub const EXPAND: Text = Text("Раскрыть", "Expand");
pub const COLLAPSE: Text = Text("Свернуть", "Collapse");
pub const CAPACITY: Text = Text("Ёмкость", "Capacity");
pub const ALLOCATABLE: Text = Text("Расход / доступно подам", "Usage / allocatable");
pub const CLUSTER_MEMORY: Text = Text("Память", "Memory");
pub const METRICS_UNAVAILABLE: Text = Text("Нет метрик", "Metrics unavailable");
pub const METRICS_PARTIAL: Text = Text("Неполные метрики", "Incomplete metrics");
pub const READY_COUNT: Text = Text("Готово", "Ready");
pub const POD_CONTAINERS_READY: Text = Text("Все контейнеры готовы", "All containers ready");
pub const NOT_READY_COUNT: Text = Text("Не готовы", "Not ready");
pub const ENABLED: Text = Text("Включены", "Enabled");
pub const EVENTS: Text = Text("События", "Events");
pub const WARNINGS_ONLY: Text = Text("Только предупреждения", "Warnings only");
pub const LAST_SEEN: Text = Text("Давность", "Last seen");
pub const EVENT_TYPE: Text = Text("Тип", "Type");
pub const OBJECT: Text = Text("Объект", "Object");
pub const REASON: Text = Text("Причина", "Reason");
pub const MESSAGE: Text = Text("Сообщение", "Message");
pub const COPY: Text = Text("Копировать", "Copy");
pub const UPDATED: Text = Text("Обновлено", "Updated");
pub const NAMESPACES: Text = Text("Неймспейсы", "Namespaces");
pub const WORKLOADS: Text = Text("Workloads", "Workloads");
pub const PODS: Text = Text("Pods", "Pods");
pub const DEPLOYMENTS: Text = Text("Deployments", "Deployments");
pub const REPLICA_SETS: Text = Text("ReplicaSets", "ReplicaSets");
pub const STATEFUL_SETS: Text = Text("StatefulSets", "StatefulSets");
pub const JOBS: Text = Text("Jobs", "Jobs");
pub const CRON_JOBS: Text = Text("CronJobs", "CronJobs");
pub const NAMESPACE: Text = Text("Неймспейс", "Namespace");
pub const PHASE: Text = Text("Фаза", "Phase");
pub const PENDING: Text = Text("Ожидание", "Pending");
pub const RUNNING: Text = Text("Выполняется", "Running");
pub const HEALTHY: Text = Text("Готовы", "Ready");
pub const PARTIAL: Text = Text("Частично готовы", "Partially ready");
pub const INACTIVE: Text = Text("Неактивны", "Inactive");
pub const UNAVAILABLE: Text = Text("Недоступны", "Unavailable");
pub const IDLE: Text = Text("Ожидают запуска", "Idle");
pub const APPLY: Text = Text("Применить", "Apply");
pub const TOTAL: Text = Text("Всего", "Total");
pub const PARTIAL_LIST: Text = Text("Неполная выборка", "Partial list");
pub const SHOW_MORE: Text = Text("Показать ещё", "Show more");
pub const NODE: Text = Text("Нода", "Node");
pub const RESTARTS: Text = Text("Перезапуски", "Restarts");
pub const IMAGES: Text = Text("Образы", "Images");
pub const OWNER: Text = Text("Владелец", "Owner");
pub const REPLICAS_READY: Text = Text("Готово / задано", "Ready / desired");
pub const AVAILABLE: Text = Text("Доступно", "Available");
pub const ACTIVE_COUNT: Text = Text("Активно", "Active");
pub const SUCCEEDED: Text = Text("Успешно", "Succeeded");
pub const FAILED: Text = Text("С ошибкой", "Failed");
pub const STARTED: Text = Text("Запуск (UTC)", "Started (UTC)");
pub const COMPLETED: Text = Text("Завершение (UTC)", "Completed (UTC)");
pub const SCHEDULE: Text = Text("Расписание", "Schedule");
pub const SUSPENDED: Text = Text("Приостановлено", "Suspended");
pub const LAST_SCHEDULE: Text = Text("Последний запуск (UTC)", "Last schedule (UTC)");
pub const LAST_SUCCESS: Text = Text("Последний успех (UTC)", "Last success (UTC)");
pub const TIME_ZONE: Text = Text("Часовой пояс", "Time zone");
pub const NAME: Text = Text("Имя", "Name");
pub const IP: Text = Text("IP-адрес", "IP address");
pub const STATUS: Text = Text("Статус", "Status");
pub const CREATED: Text = Text("Создание (UTC)", "Created (UTC)");
pub const CORDON: Text = Text("Запрет планирования (cordon)", "Cordoned");
pub const YES: Text = Text("Да", "Yes");
pub const NO: Text = Text("Нет", "No");
pub const KUBELET: Text = Text("Версия kubelet", "Kubelet version");
pub const RUNTIME: Text = Text("Среда выполнения контейнеров", "Container runtime");
pub const OS_IMAGE: Text = Text("Образ ОС", "OS image");
pub const KERNEL: Text = Text("Версия ядра", "Kernel version");
pub const ARCH: Text = Text("Архитектура", "Architecture");
pub const CPU_CAPACITY: Text = Text("CPU, всего", "CPU capacity");
pub const MEMORY_CAPACITY: Text = Text("Память, всего", "Memory capacity");
pub const POD_CAPACITY: Text = Text("Максимум подов", "Pod capacity");
pub const POD_CIDR: Text = Text("Подсеть подов", "Pod CIDR");
pub const READY: Text = Text("Готова", "Ready");
pub const NOT_READY: Text = Text("Не готова", "NotReady");
pub const UNKNOWN: Text = Text("Неизвестно", "Unknown");
pub const UNKNOWN_KIND: Text = Text("Неизвестный тип ресурса.", "Unknown resource type.");
pub const KUBECONFIG: Text = Text(
    "Не удалось прочитать kubeconfig. Проверьте KUBECONFIG или ~/.kube/config.",
    "Could not read kubeconfig. Check KUBECONFIG or ~/.kube/config.",
);
pub const CONTEXT: Text = Text(
    "Проверьте контекст и сертификаты в kubeconfig.",
    "Check the context and certificates in kubeconfig.",
);
pub const CLIENT: Text = Text(
    "Не удалось создать клиент. Проверьте TLS и способ авторизации.",
    "Could not create the client. Check TLS and authentication.",
);
pub const UNAUTHORIZED: Text = Text(
    "Не удалось войти. Проверьте авторизацию.",
    "Sign-in failed. Check your credentials.",
);
pub const FORBIDDEN: Text = Text(
    "Нет прав на просмотр этого списка.",
    "You do not have permission to view this list.",
);
pub const API_ERROR: Text = Text(
    "Kubernetes API вернул ошибку.",
    "The Kubernetes API returned an error.",
);
pub const UNREACHABLE: Text = Text(
    "Нет ответа от Kubernetes API. Проверьте сеть, TLS и авторизацию.",
    "No response from the Kubernetes API. Check the network, TLS and authentication.",
);

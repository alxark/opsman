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
pub const VERTICAL: Text = Text("Вертикальная", "Vertical");
pub const HORIZONTAL: Text = Text("Горизонтальная", "Horizontal");
pub const DETAILS: Text = Text("Сведения", "Details");
pub const CLOSE_DETAILS: Text = Text("Закрыть сведения", "Close details");
pub const HELP: Text = Text("Справка", "Help");
pub const HELP_TITLE: Text = Text("Справка Opsman", "Opsman Help");
pub const HELP_BODY: Text = Text(
    "Раскройте подключение и выберите тип ресурса. Чтобы обновить список, выберите его ещё раз. \
     Если подключиться не удалось, сверните и снова раскройте подключение.\n\n\
     Выберите ноду, чтобы открыть сведения. В меню «Вид → Компоновка» выберите вертикальную компоновку для панели справа или горизонтальную для панели снизу.\n\n\
     Под заголовками нод можно ввести регулярное выражение для имени и IP-адрес или подсеть CIDR, отметить несколько статусов и выбрать две даты в календаре. Обе даты включены в диапазон (UTC).\n\n\
     Чтобы изменить ширину панели или столбца, перетащите разделитель мышью или выберите его клавишей Tab и используйте стрелки влево и вправо.",
    "Expand a connection and select a resource to view its list. \
     Select it again to refresh. Collapse and reopen to retry a failed connection.\n\n\
     Select a node to open its details. Under View → Layout, choose Vertical for a pane on the right or Horizontal for a pane below.\n\n\
     Below the node headers, enter a name regex and an IP address or CIDR, select one or more statuses, or pick two dates. Both dates are included (UTC).\n\n\
     To resize a panel or column, drag its divider or press Tab to focus it and use the left and right arrow keys.",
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
    "Проверьте YAML и параметры appearance: theme (light, dark), language (ru, en), layout (vertical, horizontal).",
    "Check the YAML and appearance settings: theme (light, dark), language (ru, en), layout (vertical, horizontal).",
);
pub const WRITE_FAILED: Text = Text(
    "Проверьте доступ к файлу настроек.",
    "Check access to the settings file.",
);
pub const CONNECTIONS: Text = Text("Подключения", "Connections");
pub const PANEL_WIDTH: Text = Text("Ширина панели подключений", "Connections panel width");
pub const COLUMN_WIDTH: Text = Text("Ширина столбца", "Column width");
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
pub const CONNECT_FAILED: Text = Text("Не удалось подключиться.", "Could not connect.");
pub const RETRY: Text = Text(
    "Сверните и раскройте для повтора.",
    "Collapse and reopen to retry.",
);
pub const RESOURCES: Text = Text("Ресурсы", "Resources");
pub const SELECT_RESOURCE: Text = Text(
    "Раскройте подключение и выберите тип ресурса.",
    "Expand a connection and select a resource type.",
);
pub const LOADING: Text = Text("Загрузка…", "Loading…");
pub const EMPTY: Text = Text("Список пуст.", "No resources found.");
pub const LIST_FAILED: Text = Text("Не удалось загрузить список.", "Could not load the list.");
pub const STATUS_BAR: Text = Text("Строка состояния", "Status bar");
pub const ACTIVE: Text = Text("Активных подключений", "Active connections");
pub const MEMORY: Text = Text("Память Opsman", "Opsman memory");
pub const MIB: Text = Text("МиБ", "MiB");

pub const NODES: Text = Text("Ноды", "Nodes");
pub const NAMESPACES: Text = Text("Неймспейсы", "Namespaces");
pub const NAME: Text = Text("Имя", "Name");
pub const IP: Text = Text("IP-адрес", "IP address");
pub const STATUS: Text = Text("Статус", "Status");
pub const CREATED: Text = Text("Добавлена (UTC)", "Created (UTC)");
pub const CORDON: Text = Text("Запрет планирования (cordon)", "Cordoned");
pub const CORDONED: Text = Text("Да", "Yes");
pub const NOT_CORDONED: Text = Text("Нет", "No");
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

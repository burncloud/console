//! Shared action labels used by the customer site, API reference and account settings.
pub const KEYS: [&str; 18] = [
    "region",
    "auto",
    "appearance",
    "priority",
    "cached",
    "key_label",
    "message",
    "max_output",
    "send",
    "use_example",
    "api_base",
    "spend",
    "enabled",
    "disabled",
    "auth_help",
    "price_unit",
    "prompt_hint",
    "routing_help",
];

pub fn labels(locale: &str) -> Option<[&'static str; KEYS.len()]> {
    let row = match locale {
        "en" => ["Language", "Match device language", "Switch light or dark mode", "Routing preference", "Cached input", "API key", "Message", "Max output tokens", "Send", "Use example", "API base URL", "Total cost", "Active", "Disabled", "Set BURNCLOUD_API_KEY on your server. Use it as a Bearer token for each request.", "USD per million tokens", "Enter a message or try the example.", "Requests are routed automatically using this preference."],
        "zh-cn" => ["语言", "跟随设备语言", "切换明暗模式", "路由偏好", "缓存输入", "API 密钥", "消息", "最大输出 Token 数", "发送", "填入示例", "API 基础地址", "总费用", "使用中", "已禁用", "在服务端设置环境变量 BURNCLOUD_API_KEY，并在每次请求中使用 Bearer 认证。", "美元 / 百万 Token", "输入消息，或试试示例。", "系统会按此偏好自动选择通道。"],
        "zh-tw" => ["語言", "跟隨裝置語言", "切換淺色與深色模式", "路由偏好", "快取輸入", "API 金鑰", "訊息", "最大輸出 Token 數", "傳送", "填入範例", "API 基礎網址", "總費用", "使用中", "已停用", "在伺服器設定環境變數 BURNCLOUD_API_KEY，並在每次請求中使用 Bearer 驗證。", "美元 / 百萬 Token", "輸入訊息，或試試範例。", "系統會依此偏好自動選擇通道。"],
        "ja" => ["言語", "端末の言語に合わせる", "ライトモードとダークモードを切り替える", "ルーティング設定", "キャッシュ入力", "API キー", "メッセージ", "最大出力トークン数", "送信", "例を入力", "API ベース URL", "合計料金", "有効", "無効", "サーバーで環境変数 BURNCLOUD_API_KEY を設定し、各リクエストの Bearer 認証に使用します。", "100 万トークンあたりの米ドル", "メッセージを入力するか、例をお試しください。", "アカウントの設定は自動で適用されます。必要に応じてここで変更できます。"],
        "ko" => ["언어", "기기 언어 사용", "밝은 모드와 어두운 모드 전환", "라우팅 설정", "캐시 입력", "API 키", "메시지", "최대 출력 토큰 수", "보내기", "예시 입력", "API 기본 URL", "총비용", "활성", "비활성", "서버에 환경 변수 BURNCLOUD_API_KEY를 설정하고 각 요청의 Bearer 인증에 사용하세요.", "토큰 100만 개당 USD", "메시지를 입력하거나 예시를 사용하세요.", "요청에 계정 설정이 자동으로 적용됩니다. 필요하면 여기서 변경하세요."],
        "de" => ["Sprache", "Gerätesprache verwenden", "Hellen oder dunklen Modus wählen", "Routing-Einstellung", "Cache-Eingabe", "API-Schlüssel", "Nachricht", "Maximale Ausgabetokens", "Senden", "Beispiel einfügen", "API-Basis-URL", "Gesamtkosten", "Aktiv", "Deaktiviert", "Setzen Sie BURNCLOUD_API_KEY auf dem Server und verwenden Sie den Wert bei jeder Anfrage als Bearer-Token.", "USD pro Million Tokens", "Nachricht eingeben oder Beispiel ausprobieren.", "Ihre Kontoeinstellung gilt automatisch für alle Anfragen. Bei Bedarf können Sie sie hier ändern."],
        "es" => ["Idioma", "Usar el idioma del dispositivo", "Cambiar entre modo claro y oscuro", "Preferencia de enrutamiento", "En caché", "Clave de API", "Mensaje", "Máximo de tokens de salida", "Enviar", "Usar ejemplo", "URL base de la API", "Coste total", "Activa", "Desactivada", "Define BURNCLOUD_API_KEY en el servidor y usa su valor como token Bearer en cada solicitud.", "USD por millón de tokens", "Escribe un mensaje o prueba el ejemplo.", "Las solicitudes usan la preferencia de tu cuenta. Puedes cambiarla aquí si lo necesitas."],
        "ar" => ["اللغة", "استخدام لغة الجهاز", "التبديل بين المظهر الفاتح والداكن", "تفضيلات التوجيه", "إدخال مخزّن", "مفتاح API", "الرسالة", "الحد الأقصى لرموز الإخراج", "إرسال", "استخدام المثال", "عنوان API الأساسي", "التكلفة الإجمالية", "نشط", "معطّل", "اضبط متغير البيئة BURNCLOUD_API_KEY على الخادم واستخدم قيمته كرمز Bearer في كل طلب.", "دولار أمريكي لكل مليون رمز", "اكتب رسالة أو جرّب المثال.", "تستخدم الطلبات تفضيلات حسابك تلقائيًا. يمكنك تغييرها هنا عند الحاجة."],
        "fr" => ["Langue", "Utiliser la langue de l’appareil", "Changer de mode clair ou sombre", "Préférence de routage", "En cache", "Clé API", "Message", "Jetons de sortie maximum", "Envoyer", "Utiliser l’exemple", "URL de base de l’API", "Coût total", "Active", "Désactivée", "Définissez BURNCLOUD_API_KEY sur le serveur et utilisez sa valeur comme jeton Bearer pour chaque requête.", "USD par million de jetons", "Saisissez un message ou essayez l’exemple.", "Chaque requête utilise automatiquement la préférence de votre compte. Vous pouvez la modifier ici."],
        "pt" => ["Idioma", "Usar o idioma do dispositivo", "Alternar entre modo claro e escuro", "Preferência de roteamento", "Em cache", "Chave de API", "Mensagem", "Limite de tokens de saída", "Enviar", "Usar exemplo", "URL base da API", "Custo total", "Ativa", "Desativada", "Defina BURNCLOUD_API_KEY no servidor e use o valor como token Bearer em cada solicitação.", "USD por milhão de tokens", "Digite uma mensagem ou teste o exemplo.", "As solicitações usam automaticamente a preferência da conta. Altere aqui se necessário."],
        "ru" => ["Язык", "Использовать язык устройства", "Сменить светлую или тёмную тему", "Маршрутизация", "Из кеша", "Ключ API", "Сообщение", "Лимит токенов ответа", "Отправить", "Вставить пример", "Базовый URL API", "Общая стоимость", "Активен", "Отключён", "Задайте BURNCLOUD_API_KEY на сервере и используйте значение как токен Bearer в каждом запросе.", "USD за миллион токенов", "Введите сообщение или попробуйте пример.", "Запросы автоматически используют настройки аккаунта. Здесь их можно изменить."],
        "tr" => ["Dil", "Cihaz dilini kullan", "Açık veya koyu moda geç", "Yönlendirme tercihi", "Önbellek", "API anahtarı", "Mesaj", "En fazla çıktı belirteci", "Gönder", "Örneği kullan", "API temel URL’si", "Toplam maliyet", "Etkin", "Devre dışı", "Sunucuda BURNCLOUD_API_KEY değerini ayarlayın ve her istekte Bearer belirteci olarak kullanın.", "Milyon belirteç başına USD", "Mesaj yazın veya örneği deneyin.", "İsteklerde hesap tercihiniz otomatik olarak kullanılır. Gerekirse buradan değiştirebilirsiniz."],
        "pl" => ["Język", "Użyj języka urządzenia", "Przełącz jasny lub ciemny motyw", "Preferencje routingu", "Z pamięci", "Klucz API", "Wiadomość", "Limit tokenów wyjściowych", "Wyślij", "Użyj przykładu", "Bazowy adres URL API", "Łączny koszt", "Aktywny", "Wyłączony", "Ustaw BURNCLOUD_API_KEY na serwerze i użyj tej wartości jako tokenu Bearer w każdym żądaniu.", "USD za milion tokenów", "Wpisz wiadomość lub wypróbuj przykład.", "Żądania automatycznie korzystają z preferencji konta. Tutaj możesz ją zmienić."],
        "nl" => ["Taal", "Apparaattaal gebruiken", "Lichte of donkere modus kiezen", "Routeringsvoorkeur", "In cache", "API-sleutel", "Bericht", "Maximale uitvoertokens", "Versturen", "Voorbeeld gebruiken", "Basis-URL van de API", "Totale kosten", "Actief", "Uitgeschakeld", "Stel BURNCLOUD_API_KEY in op de server en gebruik de waarde als Bearer-token bij elk verzoek.", "USD per miljoen tokens", "Typ een bericht of probeer het voorbeeld.", "Verzoeken gebruiken automatisch de voorkeur van je account. Je kunt deze hier aanpassen."],
        "it" => ["Lingua", "Usa la lingua del dispositivo", "Passa al tema chiaro o scuro", "Preferenza di instradamento", "In cache", "Chiave API", "Messaggio", "Limite token di uscita", "Invia", "Usa esempio", "URL di base dell’API", "Costo totale", "Attiva", "Disattivata", "Imposta BURNCLOUD_API_KEY sul server e usa il valore come token Bearer in ogni richiesta.", "USD per milione di token", "Scrivi un messaggio o prova l’esempio.", "Le richieste usano automaticamente la preferenza dell’account. Puoi modificarla qui."],
        "vi" => ["Ngôn ngữ", "Dùng ngôn ngữ thiết bị", "Chuyển chế độ sáng hoặc tối", "Tùy chọn định tuyến", "Đầu vào đệm", "Khóa API", "Tin nhắn", "Số token đầu ra tối đa", "Gửi", "Dùng ví dụ", "URL cơ sở của API", "Tổng chi phí", "Đang dùng", "Đã tắt", "Đặt biến BURNCLOUD_API_KEY trên máy chủ và dùng giá trị đó làm mã Bearer cho mỗi yêu cầu.", "USD mỗi triệu token", "Nhập tin nhắn hoặc thử ví dụ.", "Các yêu cầu tự động dùng tùy chọn của tài khoản. Bạn có thể thay đổi tại đây."],
        "bg" => ["Език", "Използване на езика на устройството", "Смяна на светъл и тъмен режим", "Настройки за маршрутизиране", "От кеша", "API ключ", "Съобщение", "Лимит на изходните токени", "Изпращане", "Използване на пример", "Основен адрес на API", "Обща цена", "Активен", "Деактивиран", "Задайте BURNCLOUD_API_KEY на сървъра и използвайте стойността като Bearer токен при всяка заявка.", "USD за милион токена", "Въведете съобщение или опитайте примера.", "Заявките използват автоматично настройките на профила. Тук можете да ги промените."],
        "fa" => ["زبان", "استفاده از زبان دستگاه", "تغییر حالت روشن و تاریک", "تنظیمات مسیریابی", "ورودی کش‌شده", "کلید API", "پیام", "حداکثر توکن خروجی", "ارسال", "درج نمونه", "نشانی پایهٔ API", "هزینهٔ کل", "فعال", "غیرفعال", "متغیر BURNCLOUD_API_KEY را روی سرور تنظیم کنید و در هر درخواست مقدار آن را به‌عنوان توکن Bearer بفرستید.", "دلار آمریکا به‌ازای هر میلیون توکن", "پیامی بنویسید یا نمونه را امتحان کنید.", "درخواست‌ها به‌طور خودکار از تنظیمات حساب استفاده می‌کنند. در صورت نیاز اینجا تغییر دهید."],
        _ => return None,
    };
    Some(row)
}

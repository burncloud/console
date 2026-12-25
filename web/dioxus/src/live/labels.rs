//! Account notices for the same locale set as the public site.
use super::Region;

pub(super) struct Labels {
    pub(super) estimated: &'static str,
    pub(super) unknown: &'static str,
    pub(super) page: &'static str,
    pub(super) receipt: &'static str,
}

pub(super) fn labels(r: Region) -> Labels {
    let (estimated,unknown,page,receipt)=match r.code {
        "zh-cn"=>("估算请求","缺少计量的请求","仅本页","密钥已签发。明文无法恢复，请核对并撤销这把密钥。"),
        "zh-tw"=>("估算請求","缺少計量的請求","僅本頁","金鑰已核發。無法取回原始金鑰，請核對並撤銷這把金鑰。"),
        "ja"=>("推定リクエスト数","未計測のリクエスト数","このページのみ","キーが発行されました。シークレットは再表示できません。キーを確認し、取り消してください。"),
        "ko"=>("추정 요청 수","측정되지 않은 요청 수","현재 페이지","키가 발급되었습니다. 비밀 키를 다시 조회할 수 없습니다. 키를 확인하고 취소하세요."),
        "de"=>("Geschätzte Anfragen","Nicht gemessene Anfragen","aktuelle Seite","Schlüssel erstellt. Der geheime Teil kann nicht erneut angezeigt werden. Prüfen und widerrufen Sie diesen Schlüssel."),
        "es"=>("Solicitudes estimadas","Solicitudes sin medición","página actual","Clave emitida. No se puede recuperar el secreto. Verifica y revoca esta clave."),
        "ar"=>("طلبات مقدّرة","طلبات غير مقاسة","الصفحة الحالية","صدر المفتاح. لا يمكن استعادة الجزء السري. تحقّق من المفتاح وألغِه."),
        "fr"=>("Requêtes estimées","Requêtes non mesurées","page actuelle","Clé émise. Le secret ne peut pas être récupéré. Vérifiez puis révoquez cette clé."),
        "pt"=>("Pedidos estimados","Pedidos sem medição","página atual","Chave emitida. Não é possível recuperar o segredo. Verifique e revogue esta chave."),
        "ru"=>("Оценочные запросы","Запросы без замера","текущая страница","Ключ выпущен. Секретную часть восстановить нельзя. Проверьте и отзовите ключ."),
        "tr"=>("Tahmini istekler","Ölçülmeyen istekler","geçerli sayfa","Anahtar oluşturuldu. Gizli bölüm geri alınamaz. Anahtarı doğrulayıp iptal edin."),
        "pl"=>("Szacowane żądania","Żądania bez pomiaru","bieżąca strona","Wydano klucz. Nie można odzyskać tajnej części. Sprawdź i unieważnij klucz."),
        "nl"=>("Geschatte aanvragen","Niet-gemeten aanvragen","huidige pagina","Sleutel uitgegeven. Het geheim kan niet worden hersteld. Controleer deze sleutel en trek hem in."),
        "it"=>("Richieste stimate","Richieste non misurate","pagina corrente","Chiave emessa. Il segreto non è recuperabile. Verifica e revoca questa chiave."),
        "vi"=>("Yêu cầu ước tính","Yêu cầu chưa đo","trang hiện tại","Đã cấp khóa. Không thể lấy lại phần bí mật. Hãy kiểm tra và thu hồi khóa này."),
        "bg"=>("Оценени заявки","Неизмерени заявки","текуща страница","Ключът е издаден. Тайната част не може да се възстанови. Проверете и отменете този ключ."),
        "fa"=>("درخواست‌های تخمینی","درخواست‌های اندازه‌گیری‌نشده","صفحهٔ جاری","کلید صادر شد. بازیابی بخش محرمانه ممکن نیست. کلید را بررسی و لغو کنید."),
        _=>("Estimated requests","Unmetered requests","current page","Key issued. The secret cannot be retrieved. Verify and revoke this key."),
    };
    Labels {
        estimated,
        unknown,
        page,
        receipt,
    }
}

pub(crate) fn username_taken(r: Region) -> &'static str {
    match r.code {
        "zh-cn" => "该用户名已被注册。请换一个用户名，或直接登录。",
        "zh-tw" => "此使用者名稱已被註冊。請改用其他名稱，或直接登入。",
        "ja" => "このユーザー名はすでに登録されています。別のユーザー名を使うか、ログインしてください。",
        "ko" => "이미 등록된 사용자 이름입니다. 다른 이름을 사용하거나 로그인하세요.",
        "de" => {
            "Dieser Benutzername ist bereits registriert. Wählen Sie einen anderen Namen oder melden Sie sich an."
        }
        "es" => "Este nombre de usuario ya está registrado. Elige otro o inicia sesión.",
        "ar" => "اسم المستخدم هذا مسجّل بالفعل. اختر اسمًا آخر أو سجّل الدخول.",
        "fr" => {
            "Ce nom d'utilisateur est déjà enregistré. Choisissez-en un autre ou connectez-vous."
        }
        "pt" => "Este nome de usuário já está cadastrado. Escolha outro ou entre na conta.",
        "ru" => "Это имя пользователя уже зарегистрировано. Выберите другое имя или войдите.",
        "tr" => "Bu kullanıcı adı zaten kayıtlı. Başka bir ad seçin veya giriş yapın.",
        "pl" => "Ta nazwa użytkownika jest już zarejestrowana. Wybierz inną lub zaloguj się.",
        "nl" => "Deze gebruikersnaam is al geregistreerd. Kies een andere naam of log in.",
        "it" => "Questo nome utente è già registrato. Scegline un altro oppure accedi.",
        "vi" => "Tên người dùng này đã được đăng ký. Hãy chọn tên khác hoặc đăng nhập.",
        "bg" => "Това потребителско име вече е регистрирано. Изберете друго или влезте.",
        "fa" => "این نام کاربری قبلاً ثبت شده است. نام دیگری انتخاب کنید یا وارد شوید.",
        _ => "This username is already registered. Choose another username or sign in.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_locale_has_a_recovery_message() {
        let locales = crate::catalog::REGIONS;
        let messages = locales
            .iter()
            .map(|&r| labels(r).receipt)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(messages.len(), locales.len());
        let taken = locales
            .iter()
            .map(|&r| username_taken(r))
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(taken.len(), locales.len());
        assert_eq!(
            username_taken(locales[1]),
            "该用户名已被注册。请换一个用户名，或直接登录。"
        );
    }
}

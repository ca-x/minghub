package app.minghub.ming;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.Context;
import android.content.Intent;
import android.net.VpnService;
import android.os.ParcelFileDescriptor;
import java.util.Locale;

public final class MingVpn extends VpnService {
    private static volatile MingVpn active;
    private static final String CHANNEL = "ming-vpn";

    public static void start(Context context) {
        context.startForegroundService(new Intent(context, MingVpn.class));
    }

    public static void stop(Context context) {
        active = null;
        context.stopService(new Intent(context, MingVpn.class));
    }

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        String title = Locale.getDefault().getLanguage().equals("zh") ? "鸣台" : "ming";
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(CHANNEL, title, NotificationManager.IMPORTANCE_LOW));
        startForeground(33, new Notification.Builder(this, CHANNEL)
                .setSmallIcon(getApplicationInfo().icon).setContentTitle(title)
                .setContentText("VPN").setOngoing(true).build());
        active = this;
        return START_NOT_STICKY;
    }

    @Override public void onRevoke() {
        active = null;
        super.onRevoke();
    }

    @Override public void onDestroy() {
        if (active == this) active = null;
        super.onDestroy();
    }

    public static boolean available() { return active != null; }

    // The caller transfers this descriptor to the embedded EasyTier instance.
    public static int open(String addresses, String routes, String dns) throws Exception {
        MingVpn service = active;
        if (service == null) return -1;
        Builder b = service.new Builder().setSession("ming").setMtu(1380);
        b.addDisallowedApplication(service.getPackageName());
        for (String address : addresses.split(",")) {
            String[] pair = address.split("/");
            b.addAddress(pair[0], Integer.parseInt(pair[1]));
        }
        if (!dns.isEmpty()) b.addDnsServer(dns);
        for (String route : routes.split(",")) {
            if (route.isEmpty()) continue;
            String[] parts = route.split("/");
            b.addRoute(parts[0], Integer.parseInt(parts[1]));
        }
        ParcelFileDescriptor fd = b.establish();
        return fd == null ? -1 : fd.detachFd();
    }

    private static final String ALIAS = "ming.session.v1";

    private static javax.crypto.SecretKey key() throws Exception {
        java.security.KeyStore store = java.security.KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        if (store.containsAlias(ALIAS)) {
            return (javax.crypto.SecretKey) store.getKey(ALIAS, null);
        }
        javax.crypto.KeyGenerator generator = javax.crypto.KeyGenerator.getInstance("AES", "AndroidKeyStore");
        generator.init(new android.security.keystore.KeyGenParameterSpec.Builder(ALIAS,
            android.security.keystore.KeyProperties.PURPOSE_ENCRYPT | android.security.keystore.KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes("GCM").setEncryptionPaddings("NoPadding").build());
        return generator.generateKey();
    }

    public static void save(Context context, String value) throws Exception {
        android.content.SharedPreferences.Editor editor = context.getSharedPreferences(ALIAS, MODE_PRIVATE).edit();
        if (value.isEmpty()) {
            editor.clear();
        } else {
            javax.crypto.Cipher cipher = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(javax.crypto.Cipher.ENCRYPT_MODE, key());
            editor.putString("iv", android.util.Base64.encodeToString(cipher.getIV(), 2));
            editor.putString("data", android.util.Base64.encodeToString(cipher.doFinal(value.getBytes("UTF-8")), 2));
        }
        if (!editor.commit()) throw new java.io.IOException("credential store unavailable");
    }

    public static String load(Context context) throws Exception {
        android.content.SharedPreferences prefs = context.getSharedPreferences(ALIAS, MODE_PRIVATE);
        if (!prefs.contains("data")) return null;
        javax.crypto.Cipher cipher = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding");
        byte[] iv = android.util.Base64.decode(prefs.getString("iv", ""), 2);
        cipher.init(javax.crypto.Cipher.DECRYPT_MODE, key(), new javax.crypto.spec.GCMParameterSpec(128, iv));
        return new String(cipher.doFinal(android.util.Base64.decode(prefs.getString("data", ""), 2)), "UTF-8");
    }
}

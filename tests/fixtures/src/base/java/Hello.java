package org.example.hello;

public class Hello extends android.app.Activity {
    @Override
    public void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        android.widget.TextView text = new android.widget.TextView(this);
        text.setText("Hello from Android " + android.os.Build.VERSION.RELEASE);
        text.setTextSize(32);
        setContentView(text);
    }
}

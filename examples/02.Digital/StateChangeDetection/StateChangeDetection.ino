/*
  StateChangeDetection

  Counts the number of button pushes and turns on the built-in LED when the
  button is pressed a number of times equal to four.
*/

const int buttonPin = 2;
const int ledPin = 13;
const int buttonPushCounter = 4;

int counter = 0;
int buttonState = 0;
int lastButtonState = 0;

void setup() {
  pinMode(buttonPin, INPUT);
  pinMode(ledPin, OUTPUT);
  Serial.begin(9600);
}

void loop() {
  buttonState = digitalRead(buttonPin);

  if (buttonState != lastButtonState) {
    if (buttonState == HIGH) {
      counter++;
      Serial.print("number of button pushes: ");
      Serial.println(counter);
    }
    delay(50);
  }
  lastButtonState = buttonState;

  if (counter % buttonPushCounter == 0 && counter > 0) {
    digitalWrite(ledPin, HIGH);
  } else {
    digitalWrite(ledPin, LOW);
  }
}
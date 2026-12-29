package service

#Format: *"json" | "yaml"

#ServiceConfig: {
	name:   string & !=""
	port:   *8080 | int & >=1 & <=65535
	tls:    *true | bool
	format: #Format
}

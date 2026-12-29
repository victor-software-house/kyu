package service

#Port: int & >=1 & <=65535

#Config: {
	name: string & !=""
	port: *8080 | #Port
	tls:  *false | bool
}
